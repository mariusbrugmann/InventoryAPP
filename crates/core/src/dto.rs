//! Everything the UI can send or receive. Change a type here and `ui/` stops compiling
//! until it agrees (types are exported by `cargo test -p inv-app-api export_ts`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

macro_rules! dto {
    ($($(#[$m:meta])* $v:vis $k:ident $n:ident $b:tt)*) => {$(
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[ts(export_to = "types.ts")]
        $(#[$m])* $v $k $n $b
    )*};
}
macro_rules! choice {
    ($($(#[$m:meta])* $n:ident { $($v:ident),+ $(,)? })*) => {$(
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
        #[serde(rename_all = "snake_case")]
        #[ts(export_to = "types.ts")]
        $(#[$m])* pub enum $n { $($v),+ }
    )*};
}

choice! {
    SymbolPosition { Before, After }
    StockStatus { InStock, LowStock, OutOfStock }
    InventoryFilter { All, InStock, LowStock, OutOfStock, RecentlyAdded }
    InventorySort { Name, Quantity, Newest, Price }
    StockReason { Initial, Manual, Restock, Count, Sale, Void }
    StorageMode { Local, Server }
    ThemePreference { System, Light, Dark }
    PaymentMethod { Cash, Card, Mobile, Other }
    Align { Left, Center, Right }
    SyncState { Local, Idle, Syncing, Offline, Error }
    ScanSource { Phone, Usb }
    PaperWidth { Mm58, Mm80 }
    LabelLanguage { EscPos, Zpl }
    ExportKind { Database, InventoryCsv, ReceiptsCsv }
}

dto! {
    pub struct Empty {}
    pub struct IdArgs { pub id: String }

    pub struct Currency {
        /// ISO 4217 code, or any 3-letter code the store wants.
        pub code: String,
        pub symbol: String,
        pub decimals: u8,
        pub position: SymbolPosition,
    }

    // ---- inventory ----
    pub struct Item {
        pub id: String,
        pub name: String,
        pub sku: String,
        pub barcode: Option<String>,
        pub brand: String,
        pub category: String,
        /// "pcs", "bottle", "500 g"
        pub unit: String,
        /// Tax-inclusive, minor units.
        pub price_minor: i64,
        /// None = the store's default rate.
        pub tax_rate_bp: Option<u32>,
        /// None = the store's default threshold.
        pub low_stock_threshold: Option<i64>,
        /// May go below zero: a sale is never blocked by a wrong count.
        pub quantity: i64,
        pub status: StockStatus,
        pub created_at: i64,
        pub updated_at: i64,
    }
    pub struct ItemDraft {
        pub name: String,
        pub sku: String,
        pub barcode: Option<String>,
        pub brand: String,
        pub category: String,
        pub unit: String,
        pub price_minor: i64,
        pub tax_rate_bp: Option<u32>,
        pub low_stock_threshold: Option<i64>,
    }
    pub struct ItemCreateArgs { pub draft: ItemDraft, pub initial_quantity: i64 }
    pub struct ItemUpdateArgs { pub id: String, pub draft: ItemDraft }
    pub struct InventoryQuery {
        pub filter: InventoryFilter,
        /// Matches name, brand, SKU or barcode. Empty = everything.
        pub search: String,
        pub category: Option<String>,
        pub sort: InventorySort,
        pub limit: u32,
        pub offset: u32,
    }
    /// Counts respect `search` and `category` but not `filter`, so tabs can show them.
    pub struct FilterCounts { pub all: u32, pub in_stock: u32, pub low_stock: u32, pub out_of_stock: u32, pub recently_added: u32 }
    pub struct InventoryPage { pub items: Vec<Item>, pub total: u32, pub counts: FilterCounts }
    pub struct StockAdjustArgs { pub item_id: String, pub delta: i64, pub reason: StockReason, pub note: Option<String> }
    /// `quantity` is what someone counted on the shelf.
    pub struct StockCountArgs { pub item_id: String, pub quantity: i64 }
    pub struct StockMovement {
        pub id: String,
        pub item_id: String,
        pub delta: i64,
        pub reason: StockReason,
        pub note: Option<String>,
        pub receipt_id: Option<String>,
        pub device_name: String,
        pub at: i64,
    }
    pub struct CodeArgs { pub code: String }

    // ---- barcode ----
    pub struct ProductInfo { pub name: String, pub brand: String, pub category: String, pub unit: String, pub source: String }
    #[serde(tag = "status", rename_all = "snake_case")]
    pub enum LookupResult { Found { product: ProductInfo }, NotFound, Offline, Disabled, Invalid }
    pub struct KeyStroke { pub key: String, pub at_ms: f64 }
    pub struct ScanBurstArgs { pub keys: Vec<KeyStroke> }
    pub struct Scan { pub code: String, pub source: ScanSource, pub device: String, pub at: i64 }
    pub struct PhoneSession {
        pub url: String,
        /// Complete `<svg>` for the pairing QR code, `currentColor` on transparent.
        pub qr_svg: String,
        /// Typed by hand when the QR cannot be scanned.
        pub code: String,
        pub expires_at: i64,
        pub phones: Vec<String>,
    }

    // ---- receipts ----
    pub struct SaleLine { pub item_id: String, pub quantity: i64, pub unit_price_minor: i64 }
    pub struct SaleDraft { pub lines: Vec<SaleLine>, pub payment: PaymentMethod, pub note: Option<String> }
    pub struct ReceiptLine {
        pub item_id: String,
        pub name: String,
        pub quantity: i64,
        pub unit_price_minor: i64,
        pub total_minor: i64,
        pub tax_rate_bp: u32,
    }
    pub struct TaxTotal { pub rate_bp: u32, pub gross_minor: i64, pub tax_minor: i64 }
    /// A snapshot. Later price or name changes never alter an issued receipt.
    pub struct Receipt {
        pub id: String,
        /// `{register_code}-{seq:05}`, for example `K7-00042`.
        pub number: String,
        pub register_code: String,
        pub seq: i64,
        pub issued_at: i64,
        pub lines: Vec<ReceiptLine>,
        pub taxes: Vec<TaxTotal>,
        pub total_minor: i64,
        pub currency: Currency,
        pub payment: PaymentMethod,
        pub note: Option<String>,
        pub voided_at: Option<i64>,
    }
    pub struct ReceiptQuery { pub search: String, pub limit: u32, pub offset: u32 }
    pub struct ReceiptPage { pub receipts: Vec<Receipt>, pub total: u32 }
    pub struct ReceiptTemplate {
        /// `data:image/png;base64,...`
        pub logo: Option<String>,
        /// Empty = the store name from settings.
        pub title: String,
        /// Free text under the title: address, phone, VAT number. One line per line.
        pub header: String,
        pub footer: String,
        pub paper: PaperWidth,
        pub show_logo: bool,
        pub show_date: bool,
        pub show_number: bool,
        pub show_unit_price: bool,
        pub show_tax: bool,
        pub show_payment: bool,
        pub show_barcode: bool,
    }
    /// A receipt laid out for paper. The preview and the printer both consume this.
    pub struct ReceiptLayout { pub columns: u32, pub blocks: Vec<LayoutBlock> }
    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum LayoutBlock {
        Logo { data_url: String },
        Text { text: String, align: Align, bold: bool, large: bool },
        /// `left` and `right` pushed to the edges of one line.
        Row { left: String, right: String, bold: bool, large: bool },
        Rule,
        Space,
        Barcode { value: String },
    }
    /// `new_sale`: the first print of a sale just made. Only that opens the cash drawer.
    pub struct ReceiptPrintArgs { pub id: String, pub new_sale: bool }
    pub struct TemplateArgs { pub template: ReceiptTemplate }

    // ---- printers ----
    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum PrinterConnection { Network { host: String, port: u16 }, System { name: String } }
    pub struct ReceiptPrinter { pub connection: PrinterConnection, pub cut: bool, pub open_drawer: bool }
    pub struct LabelPrinter { pub connection: PrinterConnection, pub language: LabelLanguage, pub width_mm: u32, pub height_mm: u32 }
    pub struct PrinterTestArgs { pub printer: ReceiptPrinter }
    pub struct LabelPrintArgs { pub item_id: String, pub copies: u32 }

    // ---- settings ----
    pub struct Settings {
        pub setup_complete: bool,
        pub store_name: String,
        pub currency: Currency,
        pub default_low_stock_threshold: i64,
        pub default_tax_rate_bp: u32,
        pub storage_mode: StorageMode,
        pub server_url: Option<String>,
        pub device_name: String,
        pub register_code: String,
        pub lookup_enabled: bool,
        pub auto_print: bool,
        pub theme: ThemePreference,
        pub template: ReceiptTemplate,
        pub receipt_printer: Option<ReceiptPrinter>,
        pub label_printer: Option<LabelPrinter>,
    }
    /// Absent field = unchanged. Printers: `null` inside `Some` is not expressible, use `clear_*`.
    #[derive(Default)]
    #[serde(default)]
    #[ts(optional_fields)]
    pub struct SettingsPatch {
        pub store_name: Option<String>,
        pub currency: Option<Currency>,
        pub default_low_stock_threshold: Option<i64>,
        pub default_tax_rate_bp: Option<u32>,
        pub device_name: Option<String>,
        pub lookup_enabled: Option<bool>,
        pub auto_print: Option<bool>,
        pub theme: Option<ThemePreference>,
        pub template: Option<ReceiptTemplate>,
        pub receipt_printer: Option<ReceiptPrinter>,
        pub label_printer: Option<LabelPrinter>,
        pub clear_receipt_printer: Option<bool>,
        pub clear_label_printer: Option<bool>,
    }
    pub struct SetupArgs {
        pub store_name: String,
        pub currency: Currency,
        pub default_low_stock_threshold: i64,
        pub default_tax_rate_bp: u32,
        /// None = local only.
        pub server: Option<ServerArgs>,
        pub receipt_printer: Option<ReceiptPrinter>,
    }

    // ---- server & sync ----
    pub struct ServerArgs { pub url: String, pub token: String }
    /// `store_name` is set when the server already holds a store this register would join.
    pub struct ServerInfo { pub url: String, pub store_name: Option<String>, pub latency_ms: u32 }
    pub struct SyncStatus { pub state: SyncState, pub pending: u32, pub last_synced_at: Option<i64>, pub message: Option<String> }

    // ---- host ----
    /// Raw values from the OS. The UI derives its palette from these.
    pub struct SystemTheme { pub accent: Option<String>, pub dark: bool }
    pub struct BootInfo { pub settings: Settings, pub system_theme: SystemTheme, pub version: String }
    pub struct ExportArgs { pub kind: ExportKind }
    /// `path` is None when the save dialog was cancelled.
    pub struct ExportResult { pub path: Option<String> }

    /// Pushed from backend to UI.
    #[allow(clippy::large_enum_variant)]
    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum AppEvent {
        Scan { scan: Scan },
        PhoneSession { session: Option<PhoneSession> },
        Sync { status: SyncStatus },
        /// Data changed underneath the UI (a sync pulled events). Refetch.
        DataChanged,
        SettingsChanged { settings: Settings },
        Theme { theme: SystemTheme },
    }
}

impl Default for ReceiptTemplate {
    /// The minimal receipt: name, number, date, lines, total.
    fn default() -> Self {
        Self {
            logo: None,
            title: String::new(),
            header: String::new(),
            footer: String::new(),
            paper: PaperWidth::Mm80,
            show_logo: false,
            show_date: true,
            show_number: true,
            show_unit_price: false,
            show_tax: true,
            show_payment: false,
            show_barcode: false,
        }
    }
}

impl PaperWidth {
    /// Characters per line in font A.
    pub fn columns(self) -> u32 {
        match self {
            PaperWidth::Mm58 => 32,
            PaperWidth::Mm80 => 48,
        }
    }
}

impl StockStatus {
    pub fn of(quantity: i64, threshold: i64) -> Self {
        if quantity <= 0 {
            StockStatus::OutOfStock
        } else if quantity <= threshold {
            StockStatus::LowStock
        } else {
            StockStatus::InStock
        }
    }
}
