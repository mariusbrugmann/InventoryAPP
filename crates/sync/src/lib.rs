//! Talks to the sync server for a [`Store`]: connect once, then `run_once` whenever.
//!
//! Every step can be interrupted and repeated: the server ignores events it has, and so
//! does the store. An error of kind `Network` means "try again later"; any other kind
//! needs the shopkeeper. A sync stops by itself, saving nothing more, once the store is
//! connected elsewhere, disconnected or restored.

mod address;
mod client;

use client::Client;
use inv_core::sync::{RegisterRequest, SyncEvent};
use inv_core::*;
use inv_storage::{NewServer, Session, Store};

const BATCH_EVENTS: usize = 500;
/// Small enough that a slow line shows progress: what arrived is not sent again.
const BATCH_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outcome {
    pub pushed: usize,
    /// Events that were new to this register. Its own do not count.
    pub pulled: usize,
}

/// A sync that stopped part-way. What `done` counts is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interrupted {
    pub error: ApiError,
    pub done: Outcome,
}

/// Checks the address and the token without changing anything.
pub fn test(args: &ServerArgs) -> ApiResult<ServerInfo> {
    Client::new(args)?.info()
}

/// Joins the server's store, or starts it with this register's data.
///
/// The server's whole log is read before anything is saved, so a failure leaves the store
/// exactly as it was. Local changes are not sent yet; that is the next `run_once`.
pub fn connect(store: &Store, args: &ServerArgs) -> ApiResult<Settings> {
    let generation = store.generation();
    let client = Client::new(args)?;
    let joining_existing = client.info()?.store_name.is_some();
    let settings = store.settings()?;
    let reply = client.register(&RegisterRequest {
        device_id: store.device_id(),
        name: settings.device_name,
        register_code: settings.register_code,
    })?;
    let mut events = Vec::new();
    let mut cursor = store.cursor_for(&reply.store_id)?;
    loop {
        let page = client.pull(cursor, BATCH_EVENTS)?;
        events.extend(page.events);
        if let Some(problem) = page.problem {
            return Err(problem);
        }
        cursor = page.cursor;
        if !page.has_more {
            break;
        }
    }
    store.set_server(generation, &NewServer { args: client.args(), reply: &reply, joining_existing, events: &events, cursor })
}

/// Sends what is waiting, then fetches what is new. Does nothing for a local-only store.
pub fn run_once(store: &Store) -> Result<Outcome, Interrupted> {
    let mut done = Outcome::default();
    match exchange(store, &mut done) {
        Ok(()) => Ok(done),
        Err(error) => Err(Interrupted { error, done }),
    }
}

fn exchange(store: &Store, done: &mut Outcome) -> ApiResult<()> {
    let Some(session) = store.session()? else { return Ok(()) };
    let client = Client::new(session.server())?;
    client.check_version()?;
    push(&session, &client, &mut done.pushed)?;
    pull(&session, &client, &mut done.pulled)?;
    session.set_last_synced_at(now_ms())
}

fn push(session: &Session, client: &Client, pushed: &mut usize) -> ApiResult<()> {
    loop {
        let batch = within_size(session.pending_events(BATCH_EVENTS)?, BATCH_BYTES);
        if batch.is_empty() {
            return Ok(());
        }
        let ids: Vec<String> = batch.iter().map(|e| e.event_id.clone()).collect();
        client.push(batch)?;
        session.mark_pushed(&ids)?;
        *pushed += ids.len();
    }
}

fn pull(session: &Session, client: &Client, pulled: &mut usize) -> ApiResult<()> {
    loop {
        let page = client.pull(session.cursor()?, BATCH_EVENTS)?;
        *pulled += session.apply_remote(&page.events, page.cursor)?;
        if let Some(problem) = page.problem {
            return Err(problem);
        }
        if !page.has_more {
            return Ok(());
        }
    }
}

/// The longest start of `events` that fits. Never empty when `events` is not, so one
/// oversized event cannot block the rest without the server saying so.
fn within_size(mut events: Vec<SyncEvent>, max_bytes: usize) -> Vec<SyncEvent> {
    let mut bytes = 0;
    let fits = events
        .iter()
        .take_while(|e| {
            bytes += serde_json::to_vec(e).map_or(0, |json| json.len());
            bytes <= max_bytes
        })
        .count();
    events.truncate(fits.max(1));
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use inv_core::sync::SyncOp;

    #[test]
    fn batches_respect_the_size_cap() {
        let event = |id: &str| SyncEvent {
            event_id: id.into(),
            device_id: "x".repeat(1000),
            hlc: String::new(),
            op: SyncOp::ReceiptVoided { receipt_id: String::new(), at: 0 },
        };
        let events = vec![event("a"), event("b"), event("c")];
        assert_eq!(within_size(events.clone(), 1 << 20).len(), 3);
        assert_eq!(within_size(events.clone(), 2500).len(), 2);
        assert_eq!(within_size(events, 10).len(), 1);
        assert!(within_size(vec![], 10).is_empty());
    }
}
