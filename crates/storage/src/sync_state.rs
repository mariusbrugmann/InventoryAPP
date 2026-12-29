//! What the sync client needs: the server, the outbox and the cursor. Calls that belong to
//! one sync must not overlap `set_server`, `clear_server` or `restore_from`; the caller
//! holds a lock for that.

use crate::error::Result;
use crate::settings::{self, REGISTER_CODE, SERVER_TOKEN, SERVER_URL, STORE};
use crate::{events, Store};
use inv_core::sync::{RegisterResponse, SyncEvent};
use inv_core::*;
use rusqlite::{params, Connection};

impl Store {
    pub fn server(&self) -> ApiResult<Option<ServerArgs>> {
        self.read(|c| {
            let url = settings::get(c, SERVER_URL)?;
            let token = settings::get(c, SERVER_TOKEN)?;
            Ok(url.zip(token).map(|(url, token)| ServerArgs { url, token }))
        })
    }

    /// Joining takes over the server's store name, currency and template, so this
    /// register's own are dropped. Reconnecting to the store it already belongs to is not
    /// joining: edits made while disconnected are kept.
    pub fn set_server(&self, args: &ServerArgs, reply: &RegisterResponse, joining_existing: bool) -> ApiResult<Settings> {
        self.write(|tx| {
            let known: Option<String> = tx.query_row("SELECT server_store_id FROM sync_cursor", [], |r| r.get(0))?;
            if known.as_deref() != Some(&reply.store_id) {
                if joining_existing {
                    tx.execute("DELETE FROM sync_events WHERE json_extract(op, '$.type') = 'store_fields'", [])?;
                    tx.execute("DELETE FROM field_clocks WHERE entity = ?1", [STORE])?;
                    // The one shared setting the server may never have been given.
                    tx.execute("DELETE FROM settings WHERE key = 'template'", [])?;
                }
                forget_progress(tx)?;
                tx.execute("UPDATE sync_cursor SET server_store_id = ?1, last_synced_at = NULL", [&reply.store_id])?;
            }
            settings::put(tx, SERVER_URL, &args.url)?;
            settings::put(tx, SERVER_TOKEN, &args.token)?;
            settings::put(tx, REGISTER_CODE, &reply.register_code)?;
            settings::announce_device(tx, self.device())?;
            settings::load(tx)
        })
    }

    /// Back to local only. Keeps the cursor, so reconnecting continues where it stopped.
    pub fn clear_server(&self) -> ApiResult<Settings> {
        self.write(|tx| {
            tx.execute("DELETE FROM settings WHERE key IN (?1, ?2)", [SERVER_URL, SERVER_TOKEN])?;
            settings::load(tx)
        })
    }

    /// Oldest first.
    pub fn pending_events(&self, limit: usize) -> ApiResult<Vec<SyncEvent>> {
        self.read(|c| {
            let mut stmt =
                c.prepare_cached("SELECT event_id, device_id, hlc, op FROM sync_events WHERE pushed = 0 ORDER BY seq LIMIT ?1")?;
            let mut rows = stmt.query([i64::try_from(limit).unwrap_or(i64::MAX)])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                let op: String = r.get(3)?;
                out.push(SyncEvent {
                    event_id: r.get(0)?,
                    device_id: r.get(1)?,
                    hlc: r.get(2)?,
                    op: serde_json::from_str(&op)?,
                });
            }
            Ok(out)
        })
    }

    pub fn pending_count(&self) -> ApiResult<u32> {
        self.read(|c| Ok(c.query_row("SELECT COUNT(*) FROM sync_events WHERE pushed = 0", [], |r| r.get(0))?))
    }

    pub fn mark_pushed(&self, event_ids: &[String]) -> ApiResult<()> {
        self.write(|tx| {
            let mut stmt = tx.prepare_cached("UPDATE sync_events SET pushed = 1 WHERE event_id = ?1")?;
            for id in event_ids {
                stmt.execute([id])?;
            }
            Ok(())
        })
    }

    pub fn cursor(&self) -> ApiResult<i64> {
        self.read(|c| Ok(c.query_row("SELECT cursor FROM sync_cursor", [], |r| r.get(0))?))
    }

    /// Applies a page and moves the cursor together. Returns how many events were new.
    pub fn apply_remote(&self, remote: &[SyncEvent], new_cursor: i64) -> ApiResult<usize> {
        self.write(|tx| {
            let mut applied = 0;
            for event in remote {
                applied += usize::from(events::receive(tx, event)?);
            }
            tx.execute("UPDATE sync_cursor SET cursor = ?1", [new_cursor])?;
            Ok(applied)
        })
    }

    pub fn last_synced_at(&self) -> ApiResult<Option<Millis>> {
        self.read(|c| Ok(c.query_row("SELECT last_synced_at FROM sync_cursor", [], |r| r.get(0))?))
    }

    pub fn set_last_synced_at(&self, at: Millis) -> ApiResult<()> {
        self.write(|tx| {
            tx.execute("UPDATE sync_cursor SET last_synced_at = ?1", params![at])?;
            Ok(())
        })
    }
}

/// The next sync sends and reads everything. Both sides ignore what they already have.
pub fn forget_progress(tx: &Connection) -> Result<()> {
    tx.execute("UPDATE sync_events SET pushed = 0", [])?;
    tx.execute("UPDATE sync_cursor SET cursor = 0", [])?;
    Ok(())
}
