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
    running: Mutex<Option<Running>>,
    wake: mpsc::Sender<()>,
}

/// A sync in progress. One of an older generation belongs to a connection that is gone: it
/// cannot save anything, so a new one may start while it waits for its server.
struct Running {
    generation: u64,
    /// Someone asked for a sync meanwhile; there may be more to send.
    again: bool,
}

impl Syncer {
    pub fn start(store: Store, host: Arc<dyn Host>) -> Arc<Self> {
        let (wake, woken) = mpsc::channel();
        let me = Arc::new(Self {
            store,
            host,
            status: Mutex::new(SyncStatus { state: SyncState::Local, pending: 0, last_synced_at: None, message: None }),
            running: Mutex::new(None),
            wake,
        });
        let weak = Arc::downgrade(&me);
        std::thread::Builder::new()
            .name("sync".into())
            .spawn(move || loop {
                match weak.upgrade() {
                    Some(s) => s.start_run(),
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

    /// A sync at once, on a thread of its own. The timer never runs one itself: it would be
    /// stuck with an old server that hangs while a new connection has changes to send.
    pub fn start_run(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || drop(me.run()));
    }

    pub fn status(&self) -> SyncStatus {
        let mut s = self.lock_status().clone();
        s.pending = self.store.pending_count().unwrap_or(0);
        match self.store.server() {
            Ok(None) => {
                s.state = SyncState::Local;
                s.message = None;
            }
            // Just connected; the first sync is about to start.
            Ok(Some(_)) if s.state == SyncState::Local => s.state = SyncState::Syncing,
            _ => {}
        }
        s
    }

    /// One full sync, now, unless one is running already. Failure is a status, not an
    /// error: the shop keeps running.
    pub fn run(&self) -> SyncStatus {
        let generation = self.store.generation();
        if !self.begin(generation) {
            let mut status = self.status();
            if status.state != SyncState::Local {
                // It may not have said so yet.
                status.state = SyncState::Syncing;
            }
            return status;
        }
        self.sync(generation);
        if self.finish(generation) {
            self.nudge();
        }
        self.status()
    }

    fn sync(&self, generation: u64) {
        if matches!(self.store.server(), Ok(None)) {
            return self.set(generation, SyncState::Local, None);
        }
        self.set(generation, SyncState::Syncing, None);
        let (done, error) = match inv_sync::run_once(&self.store) {
            Ok(done) => (done, None),
            Err(stopped) => (stopped.done, Some(stopped.error)),
        };
        match error {
            None => self.set(generation, SyncState::Idle, None),
            Some(e) if e.kind == ErrorKind::Network => self.set(generation, SyncState::Offline, Some(e.message)),
            Some(e) => self.set(generation, SyncState::Error, Some(e.message)),
        }
        if done.pulled > 0 {
            self.host.emit(AppEvent::DataChanged);
            if let Ok(settings) = self.store.settings() {
                self.host.emit(AppEvent::SettingsChanged { settings });
            }
        }
    }

    fn begin(&self, generation: u64) -> bool {
        let mut running = self.running();
        match running.as_mut().filter(|r| r.generation == generation) {
            Some(r) => {
                r.again = true;
                false
            }
            None => {
                *running = Some(Running { generation, again: false });
                true
            }
        }
    }

    /// True when another sync was asked for in the meantime.
    fn finish(&self, generation: u64) -> bool {
        self.running().take_if(|r| r.generation == generation).is_some_and(|r| r.again)
    }

    fn running(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Ignored when `generation` is over: the state then belongs to a newer connection.
    fn set(&self, generation: u64, state: SyncState, message: Option<String>) {
        let changed = {
            let mut s = self.lock_status();
            if generation != self.store.generation() {
                return;
            }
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
