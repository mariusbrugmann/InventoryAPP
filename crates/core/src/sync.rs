//! Wire protocol between a register and the sync server. JSON over HTTP, bearer token.
//!
//!   GET  /v1/health                       -> HealthResponse   (no auth)
//!   POST /v1/devices     RegisterRequest  -> RegisterResponse
//!   POST /v1/events      PushRequest      -> PushResponse     (idempotent on event_id)
//!   GET  /v1/events?after=<cursor>&limit= -> PullResponse     (includes own events)

use crate::dto::{Receipt, StockReason};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const PROTOCOL_VERSION: u32 = 1;

/// One append-only change. Never edited after it is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncEvent {
    pub event_id: String,
    pub device_id: String,
    /// Hybrid logical clock, `{millis:013}-{counter:05}-{device_id}`. Sorts as text.
    pub hlc: String,
    pub op: SyncOp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // short-lived, and boxing would leak into every match
pub enum SyncOp {
    /// Changed fields only. Each field is last-write-wins by `hlc`, so two registers editing
    /// different fields of one item both keep their edit. The first one creates the item.
    ItemFields { item_id: String, fields: Map<String, Value> },
    /// Quantities are only ever deltas. Applying every delta once, in any order, gives one answer.
    StockDelta {
        movement_id: String,
        item_id: String,
        delta: i64,
        reason: StockReason,
        note: Option<String>,
        receipt_id: Option<String>,
        at: i64,
    },
    ReceiptIssued { receipt: Receipt },
    ReceiptVoided { receipt_id: String, at: i64 },
    /// Store-wide settings (name, currency, template, threshold, tax). Last write wins per field.
    StoreFields { fields: Map<String, Value> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub service: String,
    pub protocol: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub device_id: String,
    pub name: String,
    pub register_code: String,
}

/// `register_code` differs from the request when another register already holds it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterResponse {
    pub store_id: String,
    pub register_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushRequest {
    pub events: Vec<SyncEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushResponse {
    pub accepted: usize,
    pub duplicates: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullResponse {
    pub events: Vec<SyncEvent>,
    pub cursor: i64,
    pub has_more: bool,
}
