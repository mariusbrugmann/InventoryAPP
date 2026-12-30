//! The local database. Everything the shop does commits here first; the network is never
//! involved. See docs/ARCHITECTURE.md for the schema and the sync rules.

mod backup;
mod clock;
mod csv;
mod db;
mod error;
mod events;
mod items;
mod receipts;
mod rules;
mod schema;
mod settings;
mod stock;
mod sync_state;
mod text;

pub use db::Store;
pub use sync_state::{NewServer, Session};
