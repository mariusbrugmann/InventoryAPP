// The stock list: what is asked for, what came back, and counts while they change.
import { batch, computed, effect, signal, type Signal } from "@preact/signals";
import { call, errorText, type FilterCounts, type InventoryFilter, type InventoryQuery, type InventorySort, type Item, type StockReason } from "../ipc/client";
import { CountQueue } from "../lib/countQueue";
import { PagedList, type Page } from "../lib/pagedList";
import { dataVersion } from "./app";

export const search = signal("");
/** `search` once typing pauses. */
const settledSearch = signal("");
export const filter = signal<InventoryFilter>("all");
export const category = signal<string | null>(null);
export const sort = signal<InventorySort>("name");
export const counts = signal<FilterCounts | null>(null);
export const categories = signal<string[]>([]);

/** The row the arrow keys are on. -1 = none. */
export const cursor = signal(-1);
export type Pane = { kind: "item"; id: string } | { kind: "add"; barcode: string; key: number } | null;
export const pane = signal<Pane>(null);
export const openItem = signal<Item | null>(null);

/** True when the shop has no items at all, not just none that match. */
export const shopIsEmpty = computed(
  () => counts.value?.all === 0 && settledSearch.value === "" && category.value === null,
);

const query = computed<Omit<InventoryQuery, "limit" | "offset">>(() => ({
  filter: filter.value,
  search: settledSearch.value,
  category: category.value,
  sort: sort.value,
}));

/** Counts up when a stock change was saved, so an older list answer cannot undo it. */
let changes = 0;

interface ItemPage extends Page<Item> {
  counts: FilterCounts;
  askedAt: number;
}

export const list = new PagedList<Item, ItemPage>(
  async (offset, limit) => {
    const asked = { ...query.peek(), limit, offset };
    const before = changes;
    let askedAt = tick();
    let page = await call("inventory_list", asked);
    if (before !== changes) {
      askedAt = tick();
      page = await call("inventory_list", asked);
    }
    return { rows: page.items, total: page.total, counts: page.counts, askedAt };
  },
  100,
  (page) => {
    counts.value = page.counts;
    for (const item of page.rows) observe(item, page.askedAt);
  },
);

// ---- fresh items ----
// Counts live as long as the app, so whoever fetches an item outside the list does it here.
// Otherwise the pane would show, and people would correct, an old number.

/** Orders requests and answers. */
let clock = 0;
const tick = (): number => ++clock;

/** Takes the count of an item asked for at `askedAt`. False when something newer is known. */
function observe(item: Item, askedAt: number): boolean {
  const live = liveCount(item);
  if (askedAt < live.asOf) return false;
  live.asOf = askedAt;
  live.queue.observe(item.quantity);
  return true;
}

async function fresh<T extends Item | null>(ask: () => Promise<T>): Promise<T> {
  const askedAt = tick();
  const item = await ask();
  if (item && observe(item, askedAt)) list.replace(item);
  return item;
}

export const getItem = (id: string): Promise<Item> => fresh(() => call("item_get", { id }));
export const itemByBarcode = (code: string): Promise<Item | null> => fresh(() => call("item_by_barcode", { code }));
export async function findItems(search: string, limit: number): Promise<Item[]> {
  const askedAt = tick();
  const page = await call("inventory_list", { filter: "all", search, category: null, sort: "name", limit, offset: 0 });
  for (const item of page.items) observe(item, askedAt);
  return page.items;
}

let searchTimer: ReturnType<typeof setTimeout> | undefined;
effect(() => {
  const text = search.value.trim();
  clearTimeout(searchTimer);
  if (text === settledSearch.peek()) return;
  searchTimer = setTimeout(() => (settledSearch.value = text), 90);
});

let booted = false;
/** Starts loading once there is a shop to load. */
export function startStock(): void {
  if (booted) return;
  booted = true;
  effect(() => {
    query.value;
    cursor.value = -1;
    void list.reload(true);
  });
  let seen = dataVersion.peek();
  effect(() => {
    if (dataVersion.value === seen) return;
    seen = dataVersion.value;
    refreshStock();
  });
  void loadCategories();
}

export async function loadCategories(): Promise<void> {
  try {
    categories.value = await call("categories_list", {});
    if (category.peek() !== null && !categories.peek().includes(category.peek() as string)) category.value = null;
  } catch {
    // The filter keeps what it had.
  }
}

export function refreshStock(): void {
  void list.reload();
  void loadCategories();
  const p = pane.peek();
  if (p?.kind === "item") void loadOpenItem(p.id);
}

let openTicket = 0;
export async function loadOpenItem(id: string): Promise<void> {
  try {
    const ticket = ++openTicket;
    const item = await getItem(id);
    if (isOpen(id) && ticket === openTicket) openItem.value = item;
  } catch {
    if (isOpen(id)) closePane();
  }
}

const isOpen = (id: string) => {
  const p = pane.peek();
  return p?.kind === "item" && p.id === id;
};

/** The item whose count should take the keyboard, until its pane has done so. */
export const wantsCount = signal<string | null>(null);

export function showItem(item: Item, toCount = false): void {
  batch(() => {
    wantsCount.value = toCount ? item.id : null;
    openItem.value = item;
    pane.value = { kind: "item", id: item.id };
    const i = list.indexOf(item.id);
    if (i >= 0) cursor.value = i;
  });
  void loadOpenItem(item.id);
}

let addKey = 0;
export function showAdd(barcode = ""): void {
  pane.value = { kind: "add", barcode, key: ++addKey };
}

export function closePane(): void {
  batch(() => {
    pane.value = null;
    wantsCount.value = null;
    openItem.value = null;
  });
}

/** Puts a saved item everywhere it is shown. */
export function itemSaved(item: Item): void {
  list.replace(item);
  if (isOpen(item.id)) openItem.value = item;
}

// ---- counts ----

interface Live {
  queue: CountQueue<Item>;
  value: Signal<number>;
  error: Signal<string | null>;
  /** When the newest answer about it was asked for. */
  asOf: number;
}
const queues = new Map<string, Live>();
let countsTimer: ReturnType<typeof setTimeout> | undefined;

/** Fetches the tab numbers again without touching the rows someone is working on. */
function refreshCounts(): void {
  clearTimeout(countsTimer);
  countsTimer = setTimeout(async () => {
    const asked = query.peek();
    try {
      const page = await call("inventory_list", { ...asked, limit: 1, offset: 0 });
      if (asked === query.peek()) counts.value = page.counts;
    } catch {
      // The numbers stay as they were until the next change.
    }
  }, 150);
}

export function liveCount(item: Item): Live {
  let live = queues.get(item.id);
  if (!live) {
    const value = signal<number>(item.quantity);
    const error = signal<string | null>(null);
    const queue: CountQueue<Item> = new CountQueue<Item>(item.quantity, {
      send: (c) =>
        c.kind === "count"
          ? call("stock_count", { item_id: item.id, quantity: c.quantity })
          : call("stock_adjust", { item_id: item.id, delta: c.delta, reason: c.reason, note: null }),
      onChange: () => (value.value = queue.value),
      onSaved: (saved) => {
        changes++;
        (live as Live).asOf = tick();
        if (isOpen(item.id)) openTicket++; // an open item asked for earlier is older than this one
        error.value = null;
        itemSaved(saved);
        refreshCounts();
      },
      onError: (e) => {
        error.value = `Count put back. ${errorText(e)}`;
        void getItem(item.id).catch(() => {}); // what it was may have changed meanwhile
      },
    });
    live = { queue, value, error, asOf: 0 };
    queues.set(item.id, live);
  }
  return live;
}

export function bump(item: Item, delta: number, reason: StockReason = "manual"): void {
  const live = liveCount(item);
  live.error.value = null;
  live.queue.bump(delta, reason);
}

export function setCount(item: Item, quantity: number): void {
  const live = liveCount(item);
  live.error.value = null;
  live.queue.count(quantity);
}
