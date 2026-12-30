//! Joins storage, sync, scanning and printing behind [`AppApi`].

use crate::{host::Host, syncer::Syncer, AppApi};
use inv_core::*;
use inv_net_bridge::{Asset, BridgeEvent, PhoneBridge};
use inv_scanner::Lookup;
use inv_storage::Store;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct Service {
    store: Store,
    syncer: Arc<Syncer>,
    lookup: Lookup,
    host: Arc<dyn Host>,
    data_dir: PathBuf,
    phone_page: Vec<Asset>,
    bridge: Mutex<Option<PhoneBridge>>,
}

pub struct Config {
    /// Holds the database and the phone-scanner certificate.
    pub data_dir: PathBuf,
    /// The page a phone opens, as built by `ui/`.
    pub phone_page: Vec<Asset>,
    pub lookup: Lookup,
}

impl Service {
    pub fn open(config: Config, host: Arc<dyn Host>) -> ApiResult<Self> {
        std::fs::create_dir_all(&config.data_dir)
            .map_err(|e| ApiError::internal(format!("Could not create {}: {e}", config.data_dir.display())))?;
        let store = Store::open(&config.data_dir.join("inventory.db"))?;
        Ok(Self {
            syncer: Syncer::start(store.clone(), host.clone()),
            store,
            lookup: config.lookup,
            host,
            data_dir: config.data_dir,
            phone_page: config.phone_page,
            bridge: Mutex::new(None),
        })
    }

    pub fn theme_preference(&self) -> ThemePreference {
        self.store.settings().map(|s| s.theme).unwrap_or(ThemePreference::System)
    }

    /// Every local write goes through here, so none can forget to schedule a sync.
    fn wrote<T>(&self, result: ApiResult<T>) -> ApiResult<T> {
        if result.is_ok() {
            self.syncer.nudge();
        }
        result
    }

    /// For changes of the connection, or of everything at once.
    fn replaced<T>(&self, result: ApiResult<T>) -> ApiResult<T> {
        if result.is_ok() {
            self.syncer.start_run();
        }
        result
    }

    fn receipt_printer(&self) -> ApiResult<(Settings, ReceiptPrinter)> {
        let settings = self.store.settings()?;
        let printer = settings.receipt_printer.clone().ok_or_else(|| {
            ApiError::new(ErrorKind::Printer, "No receipt printer is set up. Choose one in Settings, Printers.")
        })?;
        Ok((settings, printer))
    }

    fn bridge(&self) -> std::sync::MutexGuard<'_, Option<PhoneBridge>> {
        self.bridge.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn dated(name: &str, ext: &str) -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    format!("{name}-{}-{:02}-{:02}.{ext}", now.year(), now.month() as u8, now.day())
}

fn write_file(path: &Path, text: &str) -> ApiResult<()> {
    std::fs::write(path, text).map_err(|e| {
        ApiError::internal(format!("Could not save {}. Close it in other programs and try again. ({e})", path.display()))
    })
}

impl AppApi for Service {
    fn boot(&self, _: Empty) -> ApiResult<BootInfo> {
        Ok(BootInfo {
            settings: self.store.settings()?,
            system_theme: self.host.system_theme(),
            version: env!("CARGO_PKG_VERSION").into(),
        })
    }

    fn setup_complete(&self, args: SetupArgs) -> ApiResult<Settings> {
        // Connect first: a wrong token must leave the wizard open, not a half-made store.
        if let Some(server) = &args.server {
            let joined = inv_sync::test(server)?.store_name;
            if joined.is_none() {
                self.store.check_setup(&args)?;
            }
            inv_sync::connect(&self.store, server)?;
            if let Some(store_name) = joined {
                let shared = self.store.settings()?;
                let args = SetupArgs {
                    store_name,
                    currency: shared.currency,
                    default_low_stock_threshold: shared.default_low_stock_threshold,
                    default_tax_rate_bp: shared.default_tax_rate_bp,
                    ..args.clone()
                };
                return self.replaced(self.store.complete_setup(&args));
            }
        }
        self.replaced(self.store.complete_setup(&args))
    }

    fn settings_update(&self, patch: SettingsPatch) -> ApiResult<Settings> {
        let settings = self.wrote(self.store.update_settings(&patch))?;
        if let Some(theme) = patch.theme {
            self.host.theme_preference_changed(theme);
        }
        Ok(settings)
    }

    fn server_test(&self, args: ServerArgs) -> ApiResult<ServerInfo> {
        inv_sync::test(&args)
    }

    fn server_connect(&self, args: ServerArgs) -> ApiResult<Settings> {
        let settings = self.replaced(inv_sync::connect(&self.store, &args))?;
        self.host.emit(AppEvent::DataChanged);
        Ok(settings)
    }

    fn server_disconnect(&self, _: Empty) -> ApiResult<Settings> {
        self.replaced(self.store.clear_server())
    }

    fn sync_now(&self, _: Empty) -> ApiResult<SyncStatus> {
        Ok(self.syncer.run())
    }

    fn sync_status(&self, _: Empty) -> ApiResult<SyncStatus> {
        Ok(self.syncer.status())
    }

    fn inventory_list(&self, query: InventoryQuery) -> ApiResult<InventoryPage> {
        self.store.list_items(&query)
    }

    fn categories_list(&self, _: Empty) -> ApiResult<Vec<String>> {
        self.store.categories()
    }

    fn item_get(&self, args: IdArgs) -> ApiResult<Item> {
        self.store.item(&args.id)
    }

    fn item_by_barcode(&self, args: CodeArgs) -> ApiResult<Option<Item>> {
        match inv_scanner::canonical(&args.code) {
            Some(code) => self.store.item_by_barcode(&code),
            None => Ok(None),
        }
    }

    fn item_create(&self, args: ItemCreateArgs) -> ApiResult<Item> {
        self.wrote(self.store.create_item(&with_canonical_barcode(args.draft)?, args.initial_quantity))
    }

    fn item_update(&self, args: ItemUpdateArgs) -> ApiResult<Item> {
        self.wrote(self.store.update_item(&args.id, &with_canonical_barcode(args.draft)?))
    }

    fn item_archive(&self, args: IdArgs) -> ApiResult<Empty> {
        self.wrote(self.store.archive_item(&args.id)).map(|()| Empty {})
    }

    fn stock_adjust(&self, args: StockAdjustArgs) -> ApiResult<Item> {
        self.wrote(self.store.adjust_stock(&args))
    }

    fn stock_count(&self, args: StockCountArgs) -> ApiResult<Item> {
        self.wrote(self.store.count_stock(&args.item_id, args.quantity))
    }

    fn stock_history(&self, args: IdArgs) -> ApiResult<Vec<StockMovement>> {
        self.store.stock_history(&args.id)
    }

    fn barcode_lookup(&self, args: CodeArgs) -> ApiResult<LookupResult> {
        if !self.store.settings()?.lookup_enabled {
            return Ok(LookupResult::Disabled);
        }
        Ok(self.lookup.find(&args.code))
    }

    fn scan_burst(&self, args: ScanBurstArgs) -> ApiResult<Option<Scan>> {
        Ok(inv_scanner::classify_burst(&args.keys)
            .and_then(|code| inv_scanner::canonical(&code))
            .map(|code| Scan { code, source: ScanSource::Usb, device: "USB scanner".into(), at: now_ms() }))
    }

    fn phone_start(&self, _: Empty) -> ApiResult<PhoneSession> {
        let mut slot = self.bridge();
        if let Some(running) = slot.as_ref() {
            let session = running.session();
            if session.expires_at > now_ms() {
                return Ok(session);
            }
        }
        // Frees the port before the new bridge asks for it.
        *slot = None;
        let host = self.host.clone();
        let bridge = PhoneBridge::start(
            &self.data_dir,
            self.phone_page.clone(),
            Arc::new(move |event| match event {
                BridgeEvent::Scan(mut scan) => {
                    if let Some(code) = inv_scanner::canonical(&scan.code) {
                        scan.code = code;
                        host.emit(AppEvent::Scan { scan });
                    }
                }
                BridgeEvent::Session(session) => host.emit(AppEvent::PhoneSession { session }),
            }),
        )?;
        let session = bridge.session();
        *slot = Some(bridge);
        Ok(session)
    }

    fn phone_stop(&self, _: Empty) -> ApiResult<Empty> {
        if let Some(bridge) = self.bridge().take() {
            bridge.stop();
        }
        Ok(Empty {})
    }

    fn sale_create(&self, draft: SaleDraft) -> ApiResult<Receipt> {
        self.wrote(self.store.issue_receipt(&draft))
    }

    fn receipts_list(&self, query: ReceiptQuery) -> ApiResult<ReceiptPage> {
        self.store.receipts(&query)
    }

    fn receipt_void(&self, args: IdArgs) -> ApiResult<Receipt> {
        self.wrote(self.store.void_receipt(&args.id))
    }

    fn receipt_layout(&self, args: IdArgs) -> ApiResult<ReceiptLayout> {
        let settings = self.store.settings()?;
        Ok(inv_receipts::layout(&self.store.receipt(&args.id)?, &settings.template, &settings.store_name))
    }

    fn receipt_preview(&self, args: TemplateArgs) -> ApiResult<ReceiptLayout> {
        let settings = self.store.settings()?;
        let sample = inv_receipts::sample_receipt(&settings.currency, settings.default_tax_rate_bp);
        Ok(inv_receipts::layout(&sample, &args.template, &settings.store_name))
    }

    fn receipt_print(&self, args: ReceiptPrintArgs) -> ApiResult<Empty> {
        let (settings, mut printer) = self.receipt_printer()?;
        printer.open_drawer &= args.new_sale;
        let layout = inv_receipts::layout(&self.store.receipt(&args.id)?, &settings.template, &settings.store_name);
        inv_receipts::send(&printer.connection, &inv_receipts::render_escpos(&layout, &printer)?)?;
        Ok(Empty {})
    }

    fn label_print(&self, args: LabelPrintArgs) -> ApiResult<Empty> {
        let settings = self.store.settings()?;
        let printer = settings.label_printer.ok_or_else(|| {
            ApiError::new(ErrorKind::Printer, "No label printer is set up. Choose one in Settings, Printers.")
        })?;
        let item = self.store.item(&args.item_id)?;
        let bytes = inv_receipts::render_label(&item, &settings.currency, &printer, args.copies)?;
        inv_receipts::send(&printer.connection, &bytes)?;
        Ok(Empty {})
    }

    fn printers_list(&self, _: Empty) -> ApiResult<Vec<String>> {
        inv_receipts::system_printers()
    }

    fn printer_test(&self, args: PrinterTestArgs) -> ApiResult<Empty> {
        let settings = self.store.settings()?;
        let sample = inv_receipts::sample_receipt(&settings.currency, settings.default_tax_rate_bp);
        let name = if settings.store_name.is_empty() { "Test receipt" } else { &settings.store_name };
        let layout = inv_receipts::layout(&sample, &settings.template, name);
        inv_receipts::send(&args.printer.connection, &inv_receipts::render_escpos(&layout, &args.printer)?)?;
        Ok(Empty {})
    }

    fn export(&self, args: ExportArgs) -> ApiResult<ExportResult> {
        let name = match args.kind {
            ExportKind::Database => dated("inventory-backup", "db"),
            ExportKind::InventoryCsv => dated("inventory", "csv"),
            ExportKind::ReceiptsCsv => dated("receipts", "csv"),
        };
        let Some(path) = self.host.pick_save_path(&name) else {
            return Ok(ExportResult { path: None });
        };
        match args.kind {
            ExportKind::Database => self.store.backup_to(&path)?,
            ExportKind::InventoryCsv => write_file(&path, &self.store.inventory_csv()?)?,
            ExportKind::ReceiptsCsv => write_file(&path, &self.store.receipts_csv()?)?,
        }
        Ok(ExportResult { path: Some(path.display().to_string()) })
    }

    fn backup_restore(&self, _: Empty) -> ApiResult<bool> {
        let Some(path) = self.host.pick_backup() else {
            return Ok(false);
        };
        self.replaced(self.store.restore_from(&path))?;
        self.host.emit(AppEvent::SettingsChanged { settings: self.store.settings()? });
        self.host.emit(AppEvent::DataChanged);
        Ok(true)
    }
}

/// One product, one code, however it was scanned or typed.
fn with_canonical_barcode(mut draft: ItemDraft) -> ApiResult<ItemDraft> {
    if let Some(typed) = draft.barcode.filter(|b| !b.trim().is_empty()) {
        let code = inv_scanner::canonical(&typed)
            .ok_or_else(|| ApiError::invalid("barcode", "That barcode cannot be used. Scan it again, or leave it empty."))?;
        draft.barcode = Some(code);
    } else {
        draft.barcode = None;
    }
    Ok(draft)
}
