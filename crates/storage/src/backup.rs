use crate::error::{Error, Result};
use crate::settings::{self, DEVICE_ONLY, SERVER_URL};
use crate::{items, receipts, schema, sync_state, Store};
use inv_core::*;
use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

impl Store {
    /// Writes a complete copy without the server's address and token, so a backup on a USB
    /// stick does not open the server to whoever finds it.
    pub fn backup_to(&self, path: &Path) -> ApiResult<()> {
        if let (Some(live), Ok(target)) = (self.path().and_then(|p| p.canonicalize().ok()), path.canonicalize()) {
            if live == target {
                return Err(ApiError::invalid("path", "That is the store's own file. Choose another name for the backup."));
            }
        }
        // Edited in memory and written with VACUUM, so no trace of the token stays in unused pages.
        let copy = in_memory_copy(&self.lock())?;
        let mut partial = path.as_os_str().to_owned();
        partial.push(".partial");
        let partial = Path::new(&partial);
        let _ = std::fs::remove_file(partial);
        let written = write_redacted(&copy, partial)
            .map_err(ApiError::from)
            .and_then(|()| std::fs::rename(partial, path).map_err(cannot_write));
        if written.is_err() {
            let _ = std::fs::remove_file(partial);
        }
        written
    }

    /// Replaces the store's contents. This PC keeps its own identity, settings and connection,
    /// so restoring one backup on two PCs cannot make them issue the same receipt number.
    pub fn restore_from(&self, path: &Path) -> ApiResult<()> {
        let source = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
            .map_err(|_| ApiError::invalid("path", "That file could not be opened."))?;
        let mut incoming = validated_copy(&source)?;
        let mut live = self.lock();
        let mut replace = || -> Result<()> {
            schema::migrate(&mut incoming)?;
            keep_identity(&live, &incoming, self.device())?;
            copy_into(&incoming, &mut live)?;
            self.start_generation();
            Ok(())
        };
        Ok(replace()?)
    }
}

fn cannot_write(e: std::io::Error) -> ApiError {
    ApiError::internal(format!("The backup could not be saved there. Choose another folder. Details: {e}"))
}

fn copy_into(from: &Connection, to: &mut Connection) -> Result<()> {
    Backup::new(from, to)?.run_to_completion(1000, Duration::from_millis(20), None)?;
    Ok(())
}

fn in_memory_copy(from: &Connection) -> ApiResult<Connection> {
    let copy = || -> Result<Connection> {
        let mut to = Connection::open_in_memory()?;
        copy_into(from, &mut to)?;
        Ok(to)
    };
    Ok(copy()?)
}

fn write_redacted(copy: &Connection, path: &Path) -> Result<()> {
    sync_state::forget_server(copy)?;
    let name = path.to_str().ok_or_else(|| ApiError::invalid("path", "That file name cannot be used. Choose another."))?;
    copy.execute("VACUUM INTO ?1", [name]).map_err(|e| match Error::from(e) {
        Error::Sql(sql) if sql.sqlite_error_code() == Some(rusqlite::ErrorCode::CannotOpen) => {
            cannot_write(std::io::Error::other(sql)).into()
        }
        other => other,
    })?;
    std::fs::File::options().write(true).open(path).and_then(|f| f.sync_all()).map_err(cannot_write)?;
    Ok(())
}

fn validated_copy(source: &Connection) -> ApiResult<Connection> {
    match schema::check(source) {
        Err(Error::Sql(_)) => return Err(ApiError::invalid("path", "That file is not a store from this app. Choose another file.")),
        other => other?,
    }
    let damaged = || ApiError::invalid("path", "That backup is damaged and cannot be restored. Try an older one.");
    let copy = in_memory_copy(source).map_err(|_| damaged())?;
    match copy.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0)) {
        Ok(result) if result == "ok" => Ok(copy),
        _ => Err(damaged()),
    }
}

/// Carries over what belongs to this PC rather than to the store.
fn keep_identity(live: &Connection, incoming: &Connection, device_id: &str) -> Result<()> {
    for key in DEVICE_ONLY {
        copy_setting(live, incoming, key)?;
    }
    let mut counters = live.prepare("SELECT register_code, last_seq FROM receipt_counter")?;
    let mut rows = counters.query([])?;
    while let Some(row) = rows.next()? {
        receipts::raise_counter(incoming, &row.get::<_, String>(0)?, row.get(1)?)?;
    }

    // From zero, so the server sends back whatever the backup lacks.
    incoming.execute("UPDATE sync_cursor SET cursor = 0", [])?;
    let ours = sync_state::server_store_id(live)?;
    let connected = settings::get::<String>(live, SERVER_URL)?.is_some();
    if connected && ours != sync_state::server_store_id(incoming)? {
        rejoin(live, incoming, device_id)?;
        incoming.execute("UPDATE sync_cursor SET server_store_id = ?1", [ours])?;
    }
    let name = settings::load(incoming)?.device_name;
    settings::remember_device(incoming, device_id, &name)?;
    if connected {
        settings::announce_device(incoming, device_id)?;
    }
    Ok(())
}

/// The backup never belonged to the store this PC is connected to. As when joining, the
/// shop's shared settings stand, and the backup's must not be sent.
fn rejoin(live: &Connection, incoming: &Connection, device_id: &str) -> Result<()> {
    let backup_decimals = settings::load(incoming)?.currency.decimals;
    settings::drop_shared(incoming)?;
    sync_state::forget_progress(incoming)?;
    for key in ["store_name", "currency", "default_low_stock_threshold", "default_tax_rate_bp"] {
        copy_setting(live, incoming, key)?;
    }
    // The server sends the right price for items it knows.
    let known = live.prepare("SELECT id FROM items")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let decimals = settings::load(incoming)?.currency.decimals;
    items::rescale_prices(incoming, device_id, backup_decimals, decimals, &known)
}

fn copy_setting(from: &Connection, to: &Connection, key: &str) -> Result<()> {
    match settings::get::<Value>(from, key)? {
        Some(value) => settings::put(to, key, &value),
        None => {
            to.execute("DELETE FROM settings WHERE key = ?1", [key])?;
            Ok(())
        }
    }
}
