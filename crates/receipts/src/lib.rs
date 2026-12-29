//! Receipts and labels: layout, printer languages and transport. See docs/ARCHITECTURE.md.

mod barcode;
mod escpos;
mod label;
mod layout;
mod logo;
mod sample;
mod text;
mod transport;

pub use escpos::render_escpos;
pub use label::render_label;
pub use layout::layout;
pub use sample::sample_receipt;
pub use transport::{send, system_printers};
