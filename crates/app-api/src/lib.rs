//! The one door between UI and everything else.
//!
//! `commands!` is the complete list of what a UI can do. It produces the [`AppApi`] trait,
//! the JSON [`dispatch`] used by every host, and the TypeScript `Commands` map in
//! `ui/src/ipc/generated/`. A replacement UI needs only this list.

mod host;
mod service;
mod syncer;

pub use host::Host;
pub use inv_net_bridge::Asset;
pub use inv_scanner::Lookup;
pub use service::{Config, Service};

use inv_core::*;
use ts_rs::TS;

macro_rules! commands {
    ($($(#[$m:meta])* $name:ident($args:ty) -> $ret:ty;)*) => {
        pub trait AppApi: Send + Sync {
            $($(#[$m])* fn $name(&self, args: $args) -> ApiResult<$ret>;)*
        }

        pub fn dispatch(api: &dyn AppApi, name: &str, args: serde_json::Value) -> ApiResult<serde_json::Value> {
            match name {
                $(stringify!($name) => {
                    let args: $args = serde_json::from_value(args)
                        .map_err(|e| ApiError::internal(format!("{name}: {e}")))?;
                    let out = api.$name(args)?;
                    serde_json::to_value(out).map_err(|e| ApiError::internal(e.to_string()))
                })*
                _ => Err(ApiError::internal(format!("unknown command {name}"))),
            }
        }

        /// The `Commands` interface for TypeScript.
        pub fn typescript_commands(cfg: &ts_rs::Config) -> String {
            let mut out = String::from("export interface Commands {\n");
            $(out.push_str(&format!("  {}: {{ args: {}; ret: {} }};\n",
                stringify!($name), <$args as TS>::name(cfg), <$ret as TS>::name(cfg)));)*
            out.push_str("}\n");
            out
        }

        pub fn typescript_types(cfg: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
            <AppEvent as TS>::export_all(cfg)?;
            <ApiError as TS>::export_all(cfg)?;
            <StockMovement as TS>::export_all(cfg)?;
            $(
                <$args as TS>::export_all(cfg)?;
                match <$ret as TS>::export_all(cfg) {
                    // bool, Vec<T> and Option<T> have no file of their own. A type used only
                    // inside one is listed above.
                    Err(ts_rs::ExportError::CannotBeExported(_)) => {}
                    other => other?,
                }
            )*
            Ok(())
        }
    };
}

commands! {
    boot(Empty) -> BootInfo;
    setup_complete(SetupArgs) -> Settings;
    settings_update(SettingsPatch) -> Settings;

    server_test(ServerArgs) -> ServerInfo;
    server_connect(ServerArgs) -> Settings;
    server_disconnect(Empty) -> Settings;
    sync_now(Empty) -> SyncStatus;
    sync_status(Empty) -> SyncStatus;

    inventory_list(InventoryQuery) -> InventoryPage;
    categories_list(Empty) -> Vec<String>;
    item_get(IdArgs) -> Item;
    item_by_barcode(CodeArgs) -> Option<Item>;
    item_create(ItemCreateArgs) -> Item;
    item_update(ItemUpdateArgs) -> Item;
    /// Hides the item. Its history and receipts stay.
    item_archive(IdArgs) -> Empty;
    stock_adjust(StockAdjustArgs) -> Item;
    /// Sets the count. The difference is worked out against the stored count, never the screen's.
    stock_count(StockCountArgs) -> Item;
    stock_history(IdArgs) -> Vec<StockMovement>;

    barcode_lookup(CodeArgs) -> LookupResult;
    /// Decides whether a run of keystrokes came from a USB scanner. None = a person typing.
    scan_burst(ScanBurstArgs) -> Option<Scan>;
    phone_start(Empty) -> PhoneSession;
    phone_stop(Empty) -> Empty;

    sale_create(SaleDraft) -> Receipt;
    receipts_list(ReceiptQuery) -> ReceiptPage;
    receipt_void(IdArgs) -> Receipt;
    receipt_layout(IdArgs) -> ReceiptLayout;
    /// Lays out a sample sale with an unsaved template.
    receipt_preview(TemplateArgs) -> ReceiptLayout;
    receipt_print(ReceiptPrintArgs) -> Empty;
    label_print(LabelPrintArgs) -> Empty;
    printers_list(Empty) -> Vec<String>;
    printer_test(PrinterTestArgs) -> Empty;

    export(ExportArgs) -> ExportResult;
    /// Asks for a backup file and replaces all local data with it. False = cancelled.
    backup_restore(Empty) -> bool;
}

/// Content type for the files `ui/` builds.
pub fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("woff2") => "font/woff2",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    }
}
