# Architecture

A Windows desktop inventory and till app. Rust core, web-technology UI inside Tauri 2.

**Why Tauri:** the brief asks for a UI that can be thrown away and redesigned, stylesheets,
and an IPC boundary. Tauri gives a process boundary for free and uses the WebView2 that
ships with Windows 10/11. egui or Slint would put UI and logic in one binary with nothing
but discipline between them.

## Tree

```
crates/
  core/          types, money, sync protocol. No IO.
  storage/       SQLite, migrations, queries, event log
  sync/          client: push, pull, register
  sync-server/   self-hosted server; the same binary is the LAN daemon
  scanner/       barcode validation, online lookup, USB-scanner detection
  net-bridge/    HTTPS bridge a phone on the same network scans into
  receipts/      layout, ESC/POS, labels, printer transport
  app-api/       the command list + the service that joins the crates above
apps/
  desktop/       Tauri shell: window, Windows accent, file dialogs. No logic.
  devhost/       serves ui/ and the same commands on 127.0.0.1, for browser tests
ui/              everything visual. TypeScript, no Rust.
  src/ipc/       the only code that talks to the backend; generated/ comes from Rust
  src/theme/     tokens, palette
  src/components/ src/views/
  phone/         the page a phone opens
```

`ui/` depends on `app-api` only through generated TypeScript. No crate depends on `ui/`;
the hosts embed `ui/dist` as opaque files. `scripts/check-boundary.sh` enforces it.

## Rules every crate follows

- Money is `i64` minor units. Time is `i64` ms UTC. Quantities are `i64` whole units.
- Public functions are blocking and return `ApiResult<T>`. Messages are for a shopkeeper:
  what happened and what to do, no jargon.
- Local first. Every write commits to SQLite and returns; the network is never on that path.

## Crate interfaces (fixed; agents code against these)

```rust
// inv-storage. Store is Send + Sync + Clone (Arc inside).
Store::open(&Path) -> ApiResult<Store>;   Store::open_in_memory() -> ApiResult<Store>
device_id() -> String
settings() -> ApiResult<Settings>;        update_settings(&SettingsPatch) -> ApiResult<Settings>
check_setup(&SetupArgs) -> ApiResult<()>
complete_setup(&SetupArgs) -> ApiResult<Settings>      // args.server None always ends local
list_items(&InventoryQuery) -> ApiResult<InventoryPage>;  categories() -> ApiResult<Vec<String>>
item(&str) -> ApiResult<Item>;            item_by_barcode(&str) -> ApiResult<Option<Item>>
create_item(&ItemDraft, i64) -> ApiResult<Item>;       update_item(&str, &ItemDraft) -> ApiResult<Item>
archive_item(&str) -> ApiResult<()>;      adjust_stock(&StockAdjustArgs) -> ApiResult<Item>
count_stock(&str, i64) -> ApiResult<Item>   // sets the quantity; works out the delta itself
stock_history(&str) -> ApiResult<Vec<StockMovement>>
issue_receipt(&SaleDraft) -> ApiResult<Receipt>;       void_receipt(&str) -> ApiResult<Receipt>
receipt(&str) -> ApiResult<Receipt>;      receipts(&ReceiptQuery) -> ApiResult<ReceiptPage>
backup_to(&Path) -> ApiResult<()>;        restore_from(&Path) -> ApiResult<()>
inventory_csv() -> ApiResult<String>;     receipts_csv() -> ApiResult<String>
server() -> ApiResult<Option<ServerArgs>>
generation() -> u64                          // changes on connect, disconnect and restore
cursor_for(store_id: &str) -> ApiResult<i64>
set_server(generation: u64, &NewServer) -> ApiResult<Settings>   // one transaction; fails if the generation moved on
struct NewServer { args, reply, joining_existing, events, cursor }
clear_server() -> ApiResult<Settings>
pending_events(limit: usize) -> ApiResult<Vec<SyncEvent>>;  pending_count() -> ApiResult<u32>
mark_pushed(&[String]) -> ApiResult<()>;  cursor() -> ApiResult<i64>
apply_remote(&[SyncEvent], new_cursor: i64) -> ApiResult<usize>   // one transaction; returns newly applied
session() -> ApiResult<Option<Session>>     // what a sync works through; None = local only
// Session has server, pending_events, mark_pushed, cursor, apply_remote and set_last_synced_at.
// Each fails, inside its transaction, once the generation has changed.
last_synced_at() -> ApiResult<Option<i64>>;  set_last_synced_at(i64) -> ApiResult<()>

// inv-sync
test(&ServerArgs) -> ApiResult<ServerInfo>
connect(&Store, &ServerArgs) -> ApiResult<Settings>
run_once(&Store) -> Result<Outcome, Interrupted>
struct Outcome { pushed: usize, pulled: usize };   struct Interrupted { error: ApiError, done: Outcome }

// inv-scanner
normalize(&str) -> Option<String>         // trims, validates GTIN/ISBN check digits
Lookup::new(Vec<Box<dyn Provider>>);      Lookup::online() // the default providers
Lookup::find(&self, code: &str) -> LookupResult       // Found | NotFound | Offline | Invalid
trait Provider: Send + Sync { fn name(&self) -> &str; fn accepts(&self, code: &str) -> bool;
                              fn find(&self, code: &str) -> Result<Option<ProductInfo>, ProviderError>; }
classify_burst(&[KeyStroke]) -> Option<String>

// inv-net-bridge
struct Asset { path: String, mime: String, body: Cow<'static, [u8]> }   // path "index.html", "scan.js"
enum BridgeEvent { Scan(Scan), Session(Option<PhoneSession>) }          // None = expired or stopped
PhoneBridge::start(data_dir: &Path, assets: Vec<Asset>, on_event: Arc<dyn Fn(BridgeEvent) + Send + Sync>) -> ApiResult<PhoneBridge>
session(&self) -> PhoneSession;  stop(&self)   // Drop also stops

// inv-receipts
layout(&Receipt, &ReceiptTemplate, store_name: &str) -> ReceiptLayout
sample_receipt(&Currency, tax_rate_bp: u32) -> Receipt
render_escpos(&ReceiptLayout, &ReceiptPrinter) -> ApiResult<Vec<u8>>
render_label(&Item, &Currency, &LabelPrinter, copies: u32) -> ApiResult<Vec<u8>>
send(&PrinterConnection, &[u8]) -> ApiResult<()>;     system_printers() -> ApiResult<Vec<String>>
```

## SQLite schema (outline)

WAL, `synchronous=FULL` (a receipt must survive a power cut), foreign keys on,
`user_version` migrations.

| Table | Purpose |
|---|---|
| `settings(key PK, value)` | JSON values. Device-only keys (token, printers, register code, theme) never enter an event. |
| `items(id PK, name, sku, barcode, brand, category, unit, price_minor, tax_rate_bp, low_stock_threshold, archived, quantity, created_at, updated_at)` | `quantity` is a cache of `SUM(stock_movements.delta)`, written in the same transaction. |
| `stock_movements(id PK, item_id, delta, reason, note, receipt_id, device_id, at)` | Append-only. The primary key makes re-applying a delta a no-op. |
| `receipts(id PK, number, register_code, seq, issued_at, total_minor, body JSON, ...)` | The whole receipt as issued. |
| `receipt_voids(receipt_id PK, at)` | Separate, so a void may arrive before its receipt. |
| `receipt_counter(register_code PK, last_seq)` | Incremented in the transaction that inserts the receipt, so numbers have no gaps and no repeats. |
| `sync_events(event_id PK, device_id, hlc, op JSON, pushed)` | Append-only log of every local and remote change. |
| `field_clocks(entity, entity_id, field, hlc)` | Newest clock seen per field; decides last-write-wins. |
| `sync_cursor(id=1, server_store_id, cursor, last_synced_at)` | How far this register has read the server's log. |
| `devices(id PK, name)` | Names for stock history. |

## Sync

1. Every local write appends a `sync_events` row in the same transaction, even in local-only
   mode, so a store can connect to a server later and lose nothing.
2. Push: unpushed events in batches of 500. The server ignores an `event_id` it has.
3. Pull: `after=<cursor>` until `has_more` is false. Apply and move the cursor in one transaction.
4. Fields are last-write-wins by hybrid clock. Stock is only ever deltas. Receipts are immutable.
5. An event for an item not seen yet (delta before its fields) is stored and creates a hidden
   placeholder, filled in when the fields arrive.

**Receipt numbers across registers.** Each register owns a code (`K7`) and counts alone, so
two offline tills cannot issue the same number. The code is random at first launch; the server
hands out another on connect if it is taken.

**Joining an existing store.** The register takes the server's store name, currency and template;
its own unsent `StoreFields` are dropped. Items and stock are kept and merged. If the shop's
currency has other decimals, prices of items the server does not know are rescaled.

**Connecting is all or nothing.** The server's log is read into memory first and saved in one
transaction with the connection, so a failed connect changes nothing. Local history is sent by
the next sync. The cost is memory for the whole log, once.

**Cancelling.** Connecting, disconnecting and restoring never wait for a running sync. They start
a new generation; the old sync may still wait for its server, but can no longer read the outbox or
save anything, and a sync for the new connection runs beside it.

**Slow lines.** Batches are at most 1 MB sent and 4 MB received. A transfer may last 15 minutes but
fails after 45 seconds without a byte; small requests get 20 seconds.

**Versions.** Every sync checks the protocol version first. An unknown operation type stops the
cursor before it with "update the app", so nothing is lost. A known type with a bad value is skipped.

**Restoring a backup** keeps what belongs to the PC: identity, register code, connection, printers,
theme and the other device-only settings. A backup that never belonged to the connected store is
treated like joining: the shop's shared settings stand.

**LAN mode.** Same server binary on a back-room PC; registers use `http://192.168.x.x:4780`.
No shared-folder SQLite: file locking over SMB corrupts databases. Over the internet, put the
server behind HTTPS; the client refuses plain `http://` to a public address.

**Wrong PC clocks.** The server re-stamps events more than 10 minutes ahead of its own clock, so
one PC with a bad date cannot win every later conflict.

**Restoring a server from an old backup** is not detected: registers skip what they had already
read. Start the server on a new file instead and reconnect each register; they re-send everything.

## Phone scanning

Browsers allow the camera only on HTTPS, so the bridge serves HTTPS with a certificate it
creates once. The phone shows a warning the first time. Without the live camera, the page can
still take a photo of the barcode. Pairing lasts 10 minutes unless scans keep it alive.

- `GET /p/{token}/` page and assets
- `POST /p/{token}/hello` `{name}`
- `POST /p/{token}/scan` `{id, code, format}` -> `{ok: true}`. The phone makes one random `id` per scan and
  keeps it when it resends, so a scan counts exactly once
- `GET /` asks for the 6-digit code; `POST /pair` `{code}` -> `{token}`; five wrong codes end the session
