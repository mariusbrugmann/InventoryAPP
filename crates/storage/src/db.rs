use crate::error::Result;
use crate::{schema, settings};
use inv_core::{ApiError, ApiResult};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// A store's database. Cheap to clone; all clones share one connection.
#[derive(Clone)]
pub struct Store(Arc<Inner>);

struct Inner {
    conn: Mutex<Connection>,
    path: Option<PathBuf>,
    device_id: String,
    /// Counts changes of server and restores, so work begun before one can tell.
    generation: AtomicU64,
}

impl Store {
    pub fn open(path: &Path) -> ApiResult<Store> {
        if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(folder).map_err(|e| {
                ApiError::internal(format!("The folder {} could not be created. Details: {e}", folder.display()))
            })?;
        }
        Ok(Self::start(Connection::open(path).map_err(crate::error::Error::from)?, Some(path.to_owned()))?)
    }

    pub fn open_in_memory() -> ApiResult<Store> {
        Ok(Self::start(Connection::open_in_memory().map_err(crate::error::Error::from)?, None)?)
    }

    fn start(mut conn: Connection, path: Option<PathBuf>) -> Result<Store> {
        conn.busy_timeout(Duration::from_secs(5))?;
        schema::migrate(&mut conn)?;
        configure(&conn)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let device_id = settings::ensure_identity(&tx)?;
        tx.commit()?;
        Ok(Store(Arc::new(Inner { conn: Mutex::new(conn), path, device_id, generation: AtomicU64::new(0) })))
    }

    /// Identifies this installation. Stays the same when a backup is restored.
    pub fn device_id(&self) -> String {
        self.0.device_id.clone()
    }

    /// Differs after a connect, a disconnect or a restore.
    pub fn generation(&self) -> u64 {
        self.0.generation.load(Ordering::SeqCst)
    }

    /// Cancels the running sync. Call while holding the connection, together with the change.
    pub(crate) fn start_generation(&self) {
        self.0.generation.fetch_add(1, Ordering::SeqCst);
    }

    pub(crate) fn device(&self) -> &str {
        &self.0.device_id
    }

    pub(crate) fn path(&self) -> Option<&Path> {
        self.0.path.as_deref()
    }

    /// A panic mid-write rolled its transaction back, so the connection is still sound.
    pub(crate) fn lock(&self) -> MutexGuard<'_, Connection> {
        self.0.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> ApiResult<T> {
        Ok(f(&self.lock())?)
    }

    /// Everything `f` does commits together, or not at all.
    pub(crate) fn write<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> ApiResult<T> {
        let mut conn = self.lock();
        let run = |conn: &mut Connection| -> Result<T> {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let out = f(&tx)?;
            tx.commit()?;
            Ok(out)
        };
        Ok(run(&mut conn)?)
    }
}

/// `synchronous=FULL` because an issued receipt must survive a power cut.
fn configure(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.set_prepared_statement_cache_capacity(64);
    Ok(())
}
