//! What the sync client needs: the server, the outbox and the cursor.
//!
//! A sync works through a [`Session`]. Connecting, disconnecting and restoring never wait
//! for one: they start a new generation, and a session of an older generation can neither
//! read the outbox nor save anything.

use crate::error::Result;
use crate::settings::{self, REGISTER_CODE, SERVER_TOKEN, SERVER_URL};
use crate::{events, items, Store};
use inv_core::sync::{RegisterResponse, SyncEvent, SyncOp};
use inv_core::*;
use rusqlite::{params, Connection};
use std::collections::HashSet;

/// All that a connect learned from the server, saved in one step by [`Store::set_server`].
pub struct NewServer<'a> {
    pub args: &'a ServerArgs,
    pub reply: &'a RegisterResponse,
    /// The server already holds a store.
    pub joining_existing: bool,
    /// Everything after [`Store::cursor_for`], up to `cursor`.
    pub events: &'a [SyncEvent],
    pub cursor: i64,
}

/// One connection to one server, for the length of a sync.
pub struct Session {
    store: Store,
    server: ServerArgs,
    generation: u64,
}

fn stopped() -> ApiError {
    ApiError::new(ErrorKind::Conflict, "The connection changed in the meantime. Try again.")
}

impl Session {
    pub fn server(&self) -> &ServerArgs {
        &self.server
    }

    /// Fails once the store has moved on. Meaningful only while holding the connection.
    fn check(&self) -> ApiResult<()> {
        if self.generation == self.store.generation() {
            Ok(())
        } else {
            Err(stopped())
        }
    }

    fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> ApiResult<T> {
        self.store.read(|c| {
            self.check()?;
            f(c)
        })
    }

    fn write<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> ApiResult<T> {
        self.store.write(|tx| {
            self.check()?;
            f(tx)
        })
    }

    pub fn pending_events(&self, limit: usize) -> ApiResult<Vec<SyncEvent>> {
        self.read(|c| pending_events(c, limit))
    }

    pub fn mark_pushed(&self, event_ids: &[String]) -> ApiResult<()> {
        self.write(|tx| mark_pushed(tx, event_ids))
    }

    pub fn cursor(&self) -> ApiResult<i64> {
        self.read(cursor)
    }

    pub fn apply_remote(&self, remote: &[SyncEvent], new_cursor: i64) -> ApiResult<usize> {
        self.write(|tx| apply_remote(tx, remote, new_cursor))
    }

    pub fn set_last_synced_at(&self, at: Millis) -> ApiResult<()> {
        self.write(|tx| set_last_synced_at(tx, at))
    }
}

fn server(c: &Connection) -> Result<Option<ServerArgs>> {
    let url = settings::get(c, SERVER_URL)?;
    let token = settings::get(c, SERVER_TOKEN)?;
    Ok(url.zip(token).map(|(url, token)| ServerArgs { url, token }))
}

pub fn server_store_id(c: &Connection) -> Result<Option<String>> {
    Ok(c.query_row("SELECT server_store_id FROM sync_cursor", [], |r| r.get(0))?)
}

fn cursor(c: &Connection) -> Result<i64> {
    Ok(c.query_row("SELECT cursor FROM sync_cursor", [], |r| r.get(0))?)
}

fn pending_events(c: &Connection, limit: usize) -> Result<Vec<SyncEvent>> {
    let mut stmt = c.prepare_cached("SELECT event_id, device_id, hlc, op FROM sync_events WHERE pushed = 0 ORDER BY seq LIMIT ?1")?;
    let mut rows = stmt.query([i64::try_from(limit).unwrap_or(i64::MAX)])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let op: String = r.get(3)?;
        out.push(SyncEvent { event_id: r.get(0)?, device_id: r.get(1)?, hlc: r.get(2)?, op: serde_json::from_str(&op)? });
    }
    Ok(out)
}

fn mark_pushed(tx: &Connection, event_ids: &[String]) -> Result<()> {
    let mut stmt = tx.prepare_cached("UPDATE sync_events SET pushed = 1 WHERE event_id = ?1")?;
    for id in event_ids {
        stmt.execute([id])?;
    }
    Ok(())
}

fn apply_remote(tx: &Connection, remote: &[SyncEvent], new_cursor: i64) -> Result<usize> {
    let mut applied = 0;
    for event in remote {
        applied += usize::from(events::receive(tx, event)?);
    }
    tx.execute("UPDATE sync_cursor SET cursor = ?1", [new_cursor])?;
    Ok(applied)
}

fn set_last_synced_at(tx: &Connection, at: Millis) -> Result<()> {
    tx.execute("UPDATE sync_cursor SET last_synced_at = ?1", params![at])?;
    Ok(())
}

impl Store {
    pub fn server(&self) -> ApiResult<Option<ServerArgs>> {
        self.read(server)
    }

    /// None for a local-only store.
    pub fn session(&self) -> ApiResult<Option<Session>> {
        self.read(|c| {
            let generation = self.generation();
            Ok(server(c)?.map(|server| Session { store: self.clone(), server, generation }))
        })
    }

    /// Where reading that server's log should start: zero for a store this register is new to.
    pub fn cursor_for(&self, store_id: &str) -> ApiResult<i64> {
        self.read(|c| if server_store_id(c)?.as_deref() == Some(store_id) { cursor(c) } else { Ok(0) })
    }

    /// Joining takes over the server's store name, currency and template, so this
    /// register's own are dropped. Reconnecting to the store it already belongs to is not
    /// joining: edits made while disconnected are kept.
    ///
    /// `generation` is from before the connect began; fails if the store moved on since.
    pub fn set_server(&self, generation: u64, new: &NewServer) -> ApiResult<Settings> {
        self.write(|tx| {
            if generation != self.generation() {
                return Err(stopped().into());
            }
            let is_other_store = server_store_id(tx)?.as_deref() != Some(&new.reply.store_id);
            let joining = is_other_store && new.joining_existing;
            let own_decimals = settings::load(tx)?.currency.decimals;
            if joining {
                settings::drop_shared(tx)?;
            }
            if is_other_store {
                forget_progress(tx)?;
                tx.execute("UPDATE sync_cursor SET server_store_id = ?1, last_synced_at = NULL", [&new.reply.store_id])?;
            }
            apply_remote(tx, new.events, new.cursor)?;
            if joining {
                let decimals = settings::load(tx)?.currency.decimals;
                items::rescale_prices(tx, self.device(), own_decimals, decimals, &priced_by(new.events))?;
            }
            settings::put(tx, SERVER_URL, &new.args.url)?;
            settings::put(tx, SERVER_TOKEN, &new.args.token)?;
            settings::put(tx, REGISTER_CODE, &new.reply.register_code)?;
            settings::announce_device(tx, self.device())?;
            self.start_generation();
            settings::load(tx)
        })
    }

    /// Back to local only. Keeps the cursor, so reconnecting continues where it stopped.
    pub fn clear_server(&self) -> ApiResult<Settings> {
        self.write(|tx| {
            self.start_generation();
            forget_server(tx)?;
            settings::load(tx)
        })
    }

    /// Oldest first.
    pub fn pending_events(&self, limit: usize) -> ApiResult<Vec<SyncEvent>> {
        self.read(|c| pending_events(c, limit))
    }

    pub fn pending_count(&self) -> ApiResult<u32> {
        self.read(|c| Ok(c.query_row("SELECT COUNT(*) FROM sync_events WHERE pushed = 0", [], |r| r.get(0))?))
    }

    pub fn mark_pushed(&self, event_ids: &[String]) -> ApiResult<()> {
        self.write(|tx| mark_pushed(tx, event_ids))
    }

    pub fn cursor(&self) -> ApiResult<i64> {
        self.read(cursor)
    }

    /// Applies a page and moves the cursor together. Returns how many events were new.
    pub fn apply_remote(&self, remote: &[SyncEvent], new_cursor: i64) -> ApiResult<usize> {
        self.write(|tx| apply_remote(tx, remote, new_cursor))
    }

    pub fn last_synced_at(&self) -> ApiResult<Option<Millis>> {
        self.read(|c| Ok(c.query_row("SELECT last_synced_at FROM sync_cursor", [], |r| r.get(0))?))
    }

    pub fn set_last_synced_at(&self, at: Millis) -> ApiResult<()> {
        self.write(|tx| set_last_synced_at(tx, at))
    }
}

/// Items whose price came from the server, already in the server's currency.
fn priced_by(events: &[SyncEvent]) -> HashSet<String> {
    let priced = events.iter().filter_map(|e| match &e.op {
        SyncOp::ItemFields { item_id, fields } if fields.contains_key("price_minor") => Some(item_id.clone()),
        _ => None,
    });
    priced.collect()
}

pub fn forget_server(tx: &Connection) -> Result<()> {
    tx.execute("DELETE FROM settings WHERE key IN (?1, ?2)", [SERVER_URL, SERVER_TOKEN])?;
    Ok(())
}

/// The next sync sends and reads everything. Both sides ignore what they already have.
pub fn forget_progress(tx: &Connection) -> Result<()> {
    tx.execute("UPDATE sync_events SET pushed = 0", [])?;
    tx.execute("UPDATE sync_cursor SET cursor = 0", [])?;
    Ok(())
}
