// Generated from crates/app-api. Do not edit.
import type { BootInfo, CodeArgs, Empty, ExportArgs, ExportResult, IdArgs, InventoryPage, InventoryQuery, Item, ItemCreateArgs, ItemUpdateArgs, LabelPrintArgs, LookupResult, PhoneSession, PrinterTestArgs, Receipt, ReceiptLayout, ReceiptPage, ReceiptPrintArgs, ReceiptQuery, SaleDraft, Scan, ScanBurstArgs, ServerArgs, ServerInfo, Settings, SettingsPatch, SetupArgs, StockAdjustArgs, StockCountArgs, StockMovement, SyncStatus, TemplateArgs } from "./types";

export interface Commands {
  boot: { args: Empty; ret: BootInfo };
  setup_complete: { args: SetupArgs; ret: Settings };
  settings_update: { args: SettingsPatch; ret: Settings };
  server_test: { args: ServerArgs; ret: ServerInfo };
  server_connect: { args: ServerArgs; ret: Settings };
  server_disconnect: { args: Empty; ret: Settings };
  sync_now: { args: Empty; ret: SyncStatus };
  sync_status: { args: Empty; ret: SyncStatus };
  inventory_list: { args: InventoryQuery; ret: InventoryPage };
  categories_list: { args: Empty; ret: Array<string> };
  item_get: { args: IdArgs; ret: Item };
  item_by_barcode: { args: CodeArgs; ret: Item | null };
  item_create: { args: ItemCreateArgs; ret: Item };
  item_update: { args: ItemUpdateArgs; ret: Item };
  item_archive: { args: IdArgs; ret: Empty };
  stock_adjust: { args: StockAdjustArgs; ret: Item };
  stock_count: { args: StockCountArgs; ret: Item };
  stock_history: { args: IdArgs; ret: Array<StockMovement> };
  barcode_lookup: { args: CodeArgs; ret: LookupResult };
  scan_burst: { args: ScanBurstArgs; ret: Scan | null };
  phone_start: { args: Empty; ret: PhoneSession };
  phone_stop: { args: Empty; ret: Empty };
  sale_create: { args: SaleDraft; ret: Receipt };
  receipts_list: { args: ReceiptQuery; ret: ReceiptPage };
  receipt_void: { args: IdArgs; ret: Receipt };
  receipt_layout: { args: IdArgs; ret: ReceiptLayout };
  receipt_preview: { args: TemplateArgs; ret: ReceiptLayout };
  receipt_print: { args: ReceiptPrintArgs; ret: Empty };
  label_print: { args: LabelPrintArgs; ret: Empty };
  printers_list: { args: Empty; ret: Array<string> };
  printer_test: { args: PrinterTestArgs; ret: Empty };
  export: { args: ExportArgs; ret: ExportResult };
  backup_restore: { args: Empty; ret: boolean };
}
