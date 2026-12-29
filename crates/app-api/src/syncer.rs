//! Runs sync in the background and remembers how it went.

use crate::host::Host;
use inv_core::*;
use inv_storage::Store;
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::Duration;

const INTERVAL: Duration = Duration::from_secs(30);
/// Lets a burst of clicks become one request.
const SETTLE: Duration = Duration::from_millis(800);

pub struct Syncer {
    store: Store,
    host: Arc<dyn Host>,
    status: Mutex<SyncStatus>,
    /// Held for a whole sync, and by anything that must not overlap one.
    exclusive: Mutex<()>,
    wake: mpsc::Sender<()>,
}

impl Syncer {
    pub fn start(store: Store, host: Arc<dyn Host>) -> Arc<Self> {
        let (wake, woken) = mpsc::channel();
        let me = Arc::new(Self {
            store,
            host,
            status: Mutex::new(SyncStatus { state: SyncState::Local, pending: 0, last_synced_at: None, message: None }),
            exclusive: Mutex::new(()),
            wake,
        });
        let weak = Arc::downgrade(&me);
        std::thread::Builder::new()
            .name("sync".into())
            .spawn(move || loop {
                match weak.upgrade() {
                    Some(s) => drop(s.run()),
                    None => return,
                }
                if woken.recv_timeout(INTERVAL) == Err(mpsc::RecvTimeoutError::Disconnected) {
                    return;
                }
                std::thread::sleep(SETTLE);
                while woken.try_recv().is_ok() {}
            })
            .expect("spawn sync thread");
        me
    }

    /// Something was written locally.
    pub fn nudge(&self) {
        let _ = self.wake.send(());
    }

    pub fn exclusive(&self) -> MutexGuard<'_, ()> {
        self.exclusive.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> SyncStatus {
        let mut s = self.lock_status().clone();
        s.pending = self.store.pending_count().unwrap_or(0);
        if matches!(self.store.server(), Ok(None)) {
            s.state = SyncState::Local;
            s.message = None;
        }
        s
    }

    /// One full sync, now. Failure is a status, not an error: the shop keeps running.
    pub fn run(&self) -> SyncStatus {
        let _guard = self.exclusive();
        if matches!(self.store.server(), Ok(None)) {
            self.set(SyncState::Local, None);
            return self.status();
        }
        self.set(SyncState::Syncing, None);
        match inv_sync::run_once(&self.store) {
            Ok(outcome) => {
                self.set(SyncState::Idle, None);
                if outcome.pulled > 0 {
                    self.host.emit(AppEvent::DataChanged);
                    if let Ok(settings) = self.store.settings() {
                        self.host.emit(AppEvent::SettingsChanged { settings });
                    }
                }
            }
            Err(e) if e.kind == ErrorKind::Network => self.set(SyncState::Offline, Some(e.message)),
            Err(e) => self.set(SyncState::Error, Some(e.message)),
        }
        self.status()
    }

    fn set(&self, state: SyncState, message: Option<String>) {
        let changed = {
            let mut s = self.lock_status();
            let changed = s.state != state || s.message != message;
            s.state = state;
            s.message = message;
            s.last_synced_at = self.store.last_synced_at().ok().flatten();
            changed
        };
        if changed {
            self.host.emit(AppEvent::Sync { status: self.status() });
        }
    }

    fn lock_status(&self) -> MutexGuard<'_, SyncStatus> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }
}
