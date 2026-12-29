//! Talks to the sync server for a [`Store`]: connect once, then `run_once` whenever.
//!
//! Every step can be interrupted and repeated: the server ignores events it has, and so
//! does the store. An error of kind `Network` means "try again later"; any other kind
//! needs the shopkeeper.

mod address;
mod client;

use client::Client;
use inv_core::sync::{RegisterRequest, SyncEvent};
use inv_core::*;
use inv_storage::Store;

const BATCH_EVENTS: usize = 500;
/// A receipt template can carry a logo of megabytes, so batches are limited by size too.
const BATCH_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outcome {
    pub pushed: usize,
    /// Events that were new to this register. Its own do not count.
    pub pulled: usize,
}

/// Checks the address and the token without changing anything.
pub fn test(args: &ServerArgs) -> ApiResult<ServerInfo> {
    Client::new(args)?.info()
}

/// Joins the server's store, or starts it with this register's data. The caller must not
/// run this and `run_once` at the same time.
pub fn connect(store: &Store, args: &ServerArgs) -> ApiResult<Settings> {
    let client = Client::new(args)?;
    let joining_existing = client.info()?.store_name.is_some();
    let settings = store.settings()?;
    let reply = client.register(&RegisterRequest {
        device_id: store.device_id(),
        name: settings.device_name,
        register_code: settings.register_code,
    })?;
    store.set_server(client.args(), &reply, joining_existing)?;
    run_once(store)?;
    store.settings()
}

/// Sends what is waiting, then fetches what is new. Does nothing for a local-only store.
pub fn run_once(store: &Store) -> ApiResult<Outcome> {
    let Some(args) = store.server()? else {
        return Ok(Outcome::default());
    };
    let client = Client::new(&args)?;
    let outcome = Outcome { pushed: push(store, &client)?, pulled: pull(store, &client)? };
    store.set_last_synced_at(now_ms())?;
    Ok(outcome)
}

fn push(store: &Store, client: &Client) -> ApiResult<usize> {
    let mut pushed = 0;
    loop {
        let batch = within_size(store.pending_events(BATCH_EVENTS)?, BATCH_BYTES);
        if batch.is_empty() {
            return Ok(pushed);
        }
        let ids: Vec<String> = batch.iter().map(|e| e.event_id.clone()).collect();
        client.push(batch)?;
        store.mark_pushed(&ids)?;
        pushed += ids.len();
    }
}

fn pull(store: &Store, client: &Client) -> ApiResult<usize> {
    let mut pulled = 0;
    loop {
        let after = store.cursor()?;
        let page = client.pull(after, BATCH_EVENTS)?;
        pulled += store.apply_remote(&page.events, page.cursor)?;
        if !page.has_more {
            return Ok(pulled);
        }
        if page.cursor <= after {
            return Err(ApiError::internal("The server keeps sending the same data. Restart it, then sync again."));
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
