//! The sync server: an append-only event log for one store, over HTTP. It never looks
//! inside an event more than it must, so older servers can carry events from newer apps.

mod background;
mod http;
mod log;

pub use background::BackgroundServer;
pub use http::{serve, SERVICE};
pub use log::{Error, EventLog};
