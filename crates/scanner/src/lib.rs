//! Barcode validation, online product lookup and USB-scanner detection.
//! See docs/ARCHITECTURE.md

mod burst;
mod code;
mod lookup;
mod providers;
mod text;

pub use burst::classify_burst;
pub use code::{canonical, normalize};
pub use lookup::{Lookup, Provider, ProviderError};
pub use providers::{Concurrent, OpenFacts, OpenLibrary, UpcItemDb};
