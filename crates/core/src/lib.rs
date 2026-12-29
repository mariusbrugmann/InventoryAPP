//! Domain types shared by every crate. No IO, no UI, no SQL, no HTTP.
//!
//! Anything that crosses the UI boundary lives in [`dto`] and is exported to
//! TypeScript, so the UI and the backend cannot disagree about a shape.

pub mod codes;
pub mod dto;
pub mod error;
pub mod hlc;
pub mod money;
pub mod sync;

pub use dto::*;
pub use error::{ApiError, ApiResult, ErrorKind};

/// Milliseconds since the Unix epoch, UTC. The only time representation in the app.
pub type Millis = i64;

pub fn now_ms() -> Millis {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Time-ordered unique id.
pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}
