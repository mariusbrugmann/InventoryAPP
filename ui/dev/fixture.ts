// A pretend backend for `vite --mode fixture`: the same routes as the dev host, in memory.
// Never part of a build. POST /fixture/reset picks a scenario, POST /fixture/emit sends an event.
import type { IncomingMessage, ServerResponse } from "node:http";
import type { Plugin } from "vite";
import type { Commands } from "../src/ipc/generated/commands";
import type { ApiError, AppEvent, Item, ItemDraft, LayoutBlock, Receipt, ReceiptTemplate, Settings, SystemTheme } from "../src/ipc/generated/types";
import { formatMoney, formatPercent, formatPlain } from "../src/lib/money.ts";

type Handlers = { [K in keyof Commands]: (a: Commands[K]["args"]) => Commands[K]["ret"] | Promise<Commands[K]["ret"]> };

interface Scenario {
  setup?: boolean;
  items?: number;
  accent?: string | null;
  dark?: boolean;
  server?: boolean;
  printer?: boolean;
  /** Milliseconds before every answer. */
  delay?: number;
}

const PRODUCTS: Array<[string, string, string, string, number, string]> = [
  ["Havregryn", "Ota", "1 kg", "Pantry", 1895, "5701234567899"],
  ["Kaffe, mørkristet", "Merrild", "500 g", "Coffee and tea", 6400, "5700383000237"],
  ["Sødmælk", "Thise", "1 l", "Dairy", 1650, "5760466737111"],
  ["Rugbrød, solsikke", "Schulstad", "950 g", "Bread", 2495, ""],
  ["Tændstikker", "Tordenskjold", "10 pcs", "Household", 1200, "7310100000019"],
  ["Lakridspibe", "Malaco", "14 g", "Sweets", 500, "73100102"],
  ["Smør, saltet", "Lurpak", "200 g", "Dairy", 2395, "5740900401365"],
  ["Citronvand", "Harboe", "1,5 l", "Drinks", 1500, ""],
  ["Leverpostej", "Stryhn's", "450 g", "Dairy", 2200, ""],
  ["Opvaskemiddel, koncentreret, uden parfume, refill", "Abena", "5 l", "Household", 8995, ""],
  ["Remoulade", "K-Salat", "375 g", "Pantry", 1795, ""],
  ["Husholdningsfilm", "", "30 m", "Household", 1950, "HF-30M"],
];

const template: ReceiptTemplate = {
  logo: null, title: "", header: "", footer: "", paper: "mm80", show_logo: false, show_date: true, show_number: true,
  show_unit_price: false, show_tax: true, show_payment: false, show_barcode: false,
};

let settings: Settings;
let theme: SystemTheme;
let items: Item[];
let history: Map<string, Array<Record<string, unknown>>>;
let receipts: Receipt[];
let delay = 0;
let fail: { command: string; error: ApiError } | null = null;
let calls: Array<{ name: string; args: unknown }> = [];
let phones: string[] = [];
let ids = 0;
const listeners = new Set<ServerResponse>();

const err = (kind: ApiError["kind"], message: string, field: string | null = null): never => {
  throw { kind, message, field } satisfies ApiError;
};
const emit = (e: AppEvent) => listeners.forEach((l) => l.write(`data: ${JSON.stringify(e)}\n\n`));

function reset(s: Scenario): void {
  ids = 0;
  delay = s.delay ?? 0;
  fail = null;
  calls = [];
  phones = [];
  theme = { accent: s.accent === undefined ? "#0078D4" : s.accent, dark: s.dark ?? false };
  settings = {
    setup_complete: s.setup !== false,
    store_name: s.setup === false ? "" : "Nørregade Købmand",
    currency: { code: "DKK", symbol: "kr", decimals: 2, position: "after" },
    default_low_stock_threshold: 5,
    default_tax_rate_bp: 2500,
    storage_mode: s.server ? "server" : "local",
    server_url: s.server ? "http://192.168.1.20:4780" : null,
    device_name: "Counter",
    register_code: "K7",
    lookup_enabled: true,
    auto_print: false,
    theme: "system",
    template: { ...template, header: "Nørregade 41\n1165 København K\nCVR 31 88 04 12", footer: "Byttes inden 14 dage med bon" },
    receipt_printer: s.printer ? { connection: { type: "system", name: "EPSON TM-T20III" }, cut: true, open_drawer: false } : null,
    label_printer: s.printer ? { connection: { type: "network", host: "192.168.1.60", port: 9100 }, language: "zpl", width_mm: 50, height_mm: 30 } : null,
  };
  items = [];
  history = new Map();
  receipts = [];
  const n = s.items ?? 214;
  const day = 86_400_000;
  for (let i = 0; i < n; i++) {
    const [name, brand, unit, category, price, code] = PRODUCTS[i % PRODUCTS.length]!;
    const round = Math.floor(i / PRODUCTS.length);
    const q = [24, 3, 11, 0, 40, 126, 5, 18, 7, 2, 31, -1][(i + round) % 12]!;
    make(
      { name: round ? `${name} ${round + 1}` : name, sku: "", barcode: round ? null : code || null, brand, category, unit, price_minor: price + round * 50, tax_rate_bp: null, low_stock_threshold: null },
      q,
      Date.now() - (i < 9 ? i * day * 0.6 : 30 * day + i * 60_000),
    );
  }
  if (n > 3) {
    const lines = [[0, 2, 1], [1, 4, 0], [4, 5, 5], [6, 0, 2], [2, 3, 1]];
    lines.forEach((l, k) => {
      const r = issue({ lines: l.map((i) => ({ item_id: items[i]!.id, quantity: 1 + (i % 2), unit_price_minor: items[i]!.price_minor })), payment: k % 2 ? "cash" : "card", note: null }, false);
      r.issued_at = Date.now() - (5 - k) * 5_400_000 * (k < 2 ? 9 : 1);
    });
    receipts[2]!.voided_at = receipts[2]!.issued_at + 240_000;
  }
}

function status(i: Item): Item["status"] {
  return i.quantity <= 0 ? "out_of_stock" : i.quantity <= (i.low_stock_threshold ?? settings.default_low_stock_threshold) ? "low_stock" : "in_stock";
}

function make(d: ItemDraft, quantity: number, at = Date.now()): Item {
  const item: Item = { ...d, id: `i${++ids}`, quantity, status: "in_stock", created_at: at, updated_at: at };
  item.status = status(item);
  items.push(item);
  history.set(item.id, []);
  move(item, quantity, "initial", null, at);
  return item;
}

function move(item: Item, delta: number, reason: string, receipt_id: string | null, at = Date.now()): void {
  history.get(item.id)!.unshift({ id: `m${++ids}`, item_id: item.id, delta, reason, note: null, receipt_id, device_name: "Counter", at });
}

const find = (id: string): Item => items.find((i) => i.id === id) ?? err("not_found", "This item no longer exists.");

function adjust(item: Item, delta: number, reason: string, receipt: string | null = null): Item {
  item.quantity += delta;
  item.status = status(item);
  item.updated_at = Date.now();
  move(item, delta, reason, receipt);
  return item;
}

function issue(d: Commands["sale_create"]["args"], stock = true): Receipt {
  const seq = receipts.length + 38;
  const taxes = new Map<number, { rate_bp: number; gross_minor: number; tax_minor: number }>();
  const lines = d.lines.map((l) => {
    const item = find(l.item_id);
    const rate = item.tax_rate_bp ?? settings.default_tax_rate_bp;
    const total_minor = l.quantity * l.unit_price_minor;
    const t = taxes.get(rate) ?? { rate_bp: rate, gross_minor: 0, tax_minor: 0 };
    t.gross_minor += total_minor;
    t.tax_minor = Math.round((t.gross_minor * rate) / (10_000 + rate));
    taxes.set(rate, t);
    return { ...l, name: item.name, total_minor, tax_rate_bp: rate };
  });
  const r: Receipt = {
    id: `r${++ids}`, number: `K7-${String(seq).padStart(5, "0")}`, register_code: "K7", seq, issued_at: Date.now(), lines,
    taxes: [...taxes.values()], total_minor: lines.reduce((s, l) => s + l.total_minor, 0), currency: settings.currency,
    payment: d.payment, note: d.note, voided_at: null,
  };
  receipts.unshift(r);
  if (stock) for (const l of d.lines) adjust(find(l.item_id), -l.quantity, "sale", r.id);
  return r;
}

function layout(r: Receipt, t: ReceiptTemplate): Commands["receipt_layout"]["ret"] {
  const c = r.currency;
  const text = (s: string, align: "left" | "center" = "left", bold = false, large = false): LayoutBlock => ({ type: "text", text: s, align, bold, large });
  const row = (left: string, right: string, bold = false, large = false): LayoutBlock => ({ type: "row", left, right, bold, large });
  const b: LayoutBlock[] = [];
  if (t.show_logo && t.logo) b.push({ type: "logo", data_url: t.logo });
  b.push(text(t.title || settings.store_name, "center", true));
  for (const l of t.header.split("\n").filter(Boolean)) b.push(text(l, "center"));
  b.push({ type: "space" });
  if (r.voided_at) b.push(text("VOID", "center", true, true));
  if (t.show_number || t.show_date)
    b.push(row(t.show_number ? r.number : "", t.show_date ? new Date(r.issued_at).toLocaleString("da-DK", { dateStyle: "short", timeStyle: "short" }) : ""));
  b.push({ type: "rule" });
  for (const l of r.lines) {
    b.push(row(l.quantity > 1 ? `${l.quantity} x ${l.name}` : l.name, formatPlain(l.total_minor, c.decimals)));
    if (t.show_unit_price && l.quantity > 1) b.push(text(`  ${formatPlain(l.unit_price_minor, c.decimals)} each`));
  }
  b.push({ type: "rule" }, row("Total", formatMoney(r.total_minor, c), true, true));
  if (t.show_tax) for (const x of r.taxes) b.push(row(`VAT ${formatPercent(x.rate_bp)}%`, formatPlain(x.tax_minor, c.decimals)));
  if (t.show_payment) b.push(row("Paid by", r.payment));
  if (t.footer) b.push({ type: "space" }, ...t.footer.split("\n").map((l) => text(l, "center")));
  if (t.show_barcode) b.push({ type: "space" }, { type: "barcode", value: r.number });
  return { columns: t.paper === "mm58" ? 32 : 48, blocks: b };
}

/** Looks like a QR code; is not one. */
function fakeQr(): string {
  let d = "";
  const finder = (x: number, y: number) => [[0, 0], [18, 0], [0, 18]].some(([a, b]) => x >= a! && x < a! + 7 && y >= b! && y < b! + 7);
  for (let y = 0; y < 25; y++) for (let x = 0; x < 25; x++) if (!finder(x, y) && (x * 7 + y * 13 + x * y) % 5 < 2) d += `M${x} ${y}h1v1h-1z`;
  for (const [a, b] of [[0, 0], [18, 0], [0, 18]] as const) d += `M${a} ${b}h7v7h-7zM${a + 1} ${b + 1}v5h5v-5zM${a + 2} ${b + 2}h3v3h-3z`;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-2 -2 29 29"><path d="${d}" fill="currentColor" fill-rule="evenodd"/></svg>`;
}
const session = () => ({ url: "https://192.168.1.34:4791/p/k3n5t7/", qr_svg: fakeQr(), code: "408215", expires_at: Date.now() + 600_000, phones });

const handlers: Handlers = {
  boot: () => ({ settings, system_theme: theme, version: "0.1.0" }),
  setup_complete: (a) => {
    settings = { ...settings, ...a, setup_complete: true, storage_mode: a.server ? "server" : "local", server_url: a.server?.url ?? null, template };
    return settings;
  },
  settings_update: ({ clear_label_printer, clear_receipt_printer, ...p }) => {
    const by = p.currency ? p.currency.decimals - settings.currency.decimals : 0;
    if (by) items.forEach((i) => (i.price_minor = Math.round(i.price_minor * 10 ** by)));
    settings = { ...settings, ...p };
    if (clear_label_printer) settings.label_printer = null;
    if (clear_receipt_printer) settings.receipt_printer = null;
    return settings;
  },
  server_test: ({ url, token }) => {
    if (!/^https?:\/\//.test(url)) err("validation", "The address starts with http:// or https://, like http://192.168.1.20:4780.", "url");
    if (token === "wrong") err("validation", "The server did not accept this access token. Copy it again from the server.", "token");
    if (url.includes("down")) err("network", "No answer from that address. Check that the server is on and on the same network.");
    return { url, store_name: url.includes("empty") ? null : "Nordhavn Kiosk", latency_ms: 4 };
  },
  server_connect: ({ url }) => (settings = { ...settings, storage_mode: "server", server_url: url, store_name: "Nordhavn Kiosk" }),
  server_disconnect: () => (settings = { ...settings, storage_mode: "local", server_url: null }),
  sync_now: () => ({ state: "idle", pending: 0, last_synced_at: Date.now(), message: null }),
  sync_status: () => ({ state: settings.storage_mode === "local" ? "local" : "idle", pending: 0, last_synced_at: Date.now() - 60_000, message: null }),
  inventory_list: (q) => {
    const s = q.search.toLowerCase();
    const base = items.filter((i) => (!q.category || i.category === q.category) && [i.name, i.brand, i.sku, i.barcode ?? ""].some((x) => x.toLowerCase().includes(s)));
    const recent = (i: Item) => i.created_at > Date.now() - 7 * 86_400_000;
    const by = (f: string) => base.filter((i) => (f === "all" ? true : f === "recently_added" ? recent(i) : i.status === f));
    const sorted = by(q.filter).sort((a, b) =>
      q.sort === "quantity" ? a.quantity - b.quantity : q.sort === "price" ? a.price_minor - b.price_minor : q.sort === "newest" ? b.created_at - a.created_at : a.name.localeCompare(b.name, "da", { numeric: true }));
    return {
      items: sorted.slice(q.offset, q.offset + q.limit),
      total: sorted.length,
      counts: { all: base.length, in_stock: by("in_stock").length, low_stock: by("low_stock").length, out_of_stock: by("out_of_stock").length, recently_added: by("recently_added").length },
    };
  },
  categories_list: () => [...new Set(items.map((i) => i.category).filter(Boolean))].sort(),
  item_get: ({ id }) => find(id),
  item_by_barcode: ({ code }) => items.find((i) => i.barcode === code) ?? null,
  item_create: ({ draft, initial_quantity }) => {
    if (draft.barcode && items.some((i) => i.barcode === draft.barcode)) err("conflict", "Another item already has this barcode.", "barcode");
    return make(draft, initial_quantity);
  },
  item_update: ({ id, draft }) => {
    const item = find(id);
    if (draft.barcode && items.some((i) => i.id !== id && i.barcode === draft.barcode)) err("conflict", "Another item already has this barcode.", "barcode");
    Object.assign(item, draft, { updated_at: Date.now() });
    item.status = status(item);
    return item;
  },
  item_archive: ({ id }) => ((items = items.filter((i) => i.id !== id)), {}),
  stock_adjust: ({ item_id, delta, reason }) => adjust(find(item_id), delta, reason),
  stock_count: ({ item_id, quantity }) => adjust(find(item_id), quantity - find(item_id).quantity, "count"),
  stock_history: ({ id }) => history.get(id) as never,
  barcode_lookup: async ({ code }) => {
    if (!settings.lookup_enabled) return { status: "disabled" };
    await new Promise((r) => setTimeout(r, 400));
    if (code === "5000112637922") return { status: "found", product: { name: "Cola", brand: "Coca-Cola", category: "Drinks", unit: "330 ml", source: "Open Food Facts" } };
    if (code === "4000000000006") return { status: "offline" };
    return /^\d{8,14}$/.test(code) ? { status: "not_found" } : { status: "invalid" };
  },
  scan_burst: ({ keys }) => {
    const chars = keys.filter((k) => k.key.length === 1);
    const gap = chars.length > 1 ? (chars.at(-1)!.at_ms - chars[0]!.at_ms) / (chars.length - 1) : 1e3;
    if (chars.length < 6 || gap > 35) return null;
    return { code: chars.map((k) => k.key).join(""), source: "usb", device: "USB scanner", at: Date.now() };
  },
  phone_start: () => session(),
  phone_stop: () => ((phones = []), {}),
  sale_create: (a) => issue(a),
  receipts_list: ({ search, limit, offset }) => {
    const s = search.toLowerCase();
    const hit = receipts.filter((r) => r.number.toLowerCase().includes(s) || r.lines.some((l) => l.name.toLowerCase().includes(s)));
    return { receipts: hit.slice(offset, offset + limit), total: hit.length };
  },
  receipt_void: ({ id }) => {
    const r = receipts.find((x) => x.id === id) ?? err("not_found", "This receipt no longer exists.");
    r.voided_at = Date.now();
    for (const l of r.lines) adjust(find(l.item_id), l.quantity, "void", r.id);
    return r;
  },
  receipt_layout: ({ id }) => layout(receipts.find((r) => r.id === id)!, settings.template),
  receipt_preview: ({ template: t }) => {
    const line = (name: string, quantity: number, unit_price_minor: number) => ({ item_id: name, name, quantity, unit_price_minor, total_minor: quantity * unit_price_minor, tax_rate_bp: 2500 });
    const lines = [line("Kaffe 500 g", 1, 6400), line("Havregryn 1 kg", 2, 1895)];
    return layout(
      { id: "x", number: "K7-00042", register_code: "K7", seq: 42, issued_at: Date.now(), lines, taxes: [{ rate_bp: 2500, gross_minor: 10190, tax_minor: 2038 }], total_minor: 10190, currency: settings.currency, payment: "card", note: null, voided_at: null },
      t,
    );
  },
  receipt_print: () => ({}),
  label_print: () => ({}),
  printers_list: () => ["EPSON TM-T20III", "HP LaserJet M110we", "Microsoft Print to PDF"],
  printer_test: ({ printer: p }) =>
    p.connection.type === "network" ? err("printer", `No printer answered at ${p.connection.host}. Check that it is on and that the address is right.`) : {},
  export: ({ kind }) => ({ path: `C:\\Users\\Shop\\Documents\\${kind === "database" ? "backup-2026-12-29.db" : kind + ".csv"}` }),
  backup_restore: () => true,
};

async function body(req: IncomingMessage): Promise<unknown> {
  let s = "";
  for await (const c of req) s += String(c);
  return s ? JSON.parse(s) : {};
}

export function fixture(): Plugin {
  reset({});
  return {
    name: "fixture-backend",
    configureServer(server) {
      server.middlewares.use(async (req, res, next) => {
        const url = (req.url ?? "").split("?")[0] ?? "";
        const json = (code: number, v: unknown) => {
          res.writeHead(code, { "content-type": "application/json" });
          res.end(JSON.stringify(v));
        };
        if (url === "/events") {
          res.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-cache" });
          res.write(":\n\n");
          listeners.add(res);
          req.on("close", () => listeners.delete(res));
          return;
        }
        if (url === "/fixture/reset") return reset((await body(req)) as Scenario), json(200, {});
        if (url === "/fixture/emit") {
          const e = (await body(req)) as AppEvent;
          if (e.type === "theme") theme = e.theme;
          if (e.type === "phone_session" && e.session) e.session = { ...session(), phones: (phones = e.session.phones) };
          return emit(e), json(200, {});
        }
        if (url === "/fixture/fail") return (fail = (await body(req)) as typeof fail), json(200, {});
        if (url === "/fixture/calls") return json(200, calls);
        const name = /^\/ipc\/(\w+)$/.exec(url)?.[1] as keyof Commands | undefined;
        if (!name) return next();
        const args = await body(req);
        calls.push({ name, args });
        try {
          if (delay) await new Promise((r) => setTimeout(r, delay));
          if (fail?.command === name) {
            const e = fail.error;
            fail = null;
            throw e;
          }
          json(200, await (handlers[name] as (a: unknown) => unknown)(args));
        } catch (e) {
          json(e && typeof e === "object" && "kind" in e ? 400 : 500, e && typeof e === "object" && "kind" in e ? e : { kind: "internal", message: String(e), field: null });
        }
      });
    },
  };
}
