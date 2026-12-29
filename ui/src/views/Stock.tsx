import { useEffect, useLayoutEffect, useRef } from "preact/hooks";
import { Button, Select } from "../components/controls";
import { Icon, Mark } from "../components/Icon";
import { ShelfLabel } from "../components/ShelfLabel";
import { Stepper } from "../components/Stepper";
import { VirtualRows } from "../components/VirtualRows";
import { call, errorText, type InventoryFilter, type InventorySort, type Item } from "../ipc/client";
import { formatCount, formatMoney } from "../lib/money";
import { currency, say } from "../state/app";
import { scannerTyping, useScans } from "../state/scans";
import {
  bump, categories, category, counts, cursor, filter, list, liveCount, pane, search, setCount, shopIsEmpty, showAdd, showItem, sort,
} from "../state/stock";
import { AddItem } from "./AddItem";
import { ItemPane } from "./ItemPane";
import { canLeavePane, leavePane } from "./leave";

const ROW = 52;
const FILTERS: Array<{ value: InventoryFilter; label: string; count: keyof NonNullable<typeof counts.value> }> = [
  { value: "all", label: "All", count: "all" },
  { value: "in_stock", label: "In stock", count: "in_stock" },
  { value: "low_stock", label: "Low", count: "low_stock" },
  { value: "out_of_stock", label: "Out", count: "out_of_stock" },
  { value: "recently_added", label: "New", count: "recently_added" },
];
const SORTS: Array<{ value: InventorySort; label: string }> = [
  { value: "name", label: "Name" },
  { value: "quantity", label: "Fewest first" },
  { value: "newest", label: "Newest first" },
  { value: "price", label: "Price" },
];

const editing = () => {
  const el = document.activeElement;
  return el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement;
};

export function Stock() {
  const box = useRef<HTMLInputElement>(null);
  /** True once the arrow keys are in use, so + and - mean stock and not text. */
  const onRows = useRef(false);

  const open = async (item: Item, toCount = false) => {
    if (await canLeavePane()) showItem(item, toCount);
  };
  const add = async (barcode = "") => {
    if (await canLeavePane()) showAdd(barcode);
  };

  useScans(async (code) => {
    try {
      const item = await call("item_by_barcode", { code });
      if (item) await open(item);
      else {
        await add(code);
        say(`${code} is not in stock yet. Fill in the rest to add it.`);
      }
    } catch (e) {
      say(errorText(e));
    }
  });

  // Also when a pane closes and takes the focused control with it.
  const closed = pane.value === null;
  useLayoutEffect(() => {
    if (closed && document.activeElement === document.body) box.current?.focus();
  }, [closed]);

  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (document.querySelector("dialog[open], .popover")) return;
      const inSearch = document.activeElement === box.current;
      if (e.ctrlKey && e.key.toLowerCase() === "n") {
        e.preventDefault();
        return void add();
      }
      if ((e.ctrlKey && e.key.toLowerCase() === "f") || (e.key === "/" && !editing() && !scannerTyping())) {
        e.preventDefault();
        box.current?.focus();
        return box.current?.select();
      }
      if (e.ctrlKey || e.altKey || e.metaKey) return;
      if (e.key === "Escape") {
        e.preventDefault(); // or the same key press closes the question it opens
        if (pane.value) return void leavePane().then((left) => left && box.current?.focus());
        if (search.value) search.value = "";
        return box.current?.focus();
      }
      // Fields keep their own keys. The search box shares its arrows with the list.
      if (editing() && !inSearch) return;
      const item = list.at(cursor.value);
      const onButton = document.activeElement instanceof HTMLButtonElement;
      const move = { ArrowDown: 1, ArrowUp: -1, PageDown: 10, PageUp: -10 }[e.key];
      if (move) {
        const last = (list.total.value ?? 0) - 1;
        e.preventDefault();
        if (last < 0) return;
        cursor.value = Math.max(0, Math.min(last, cursor.value + move));
        onRows.current = true;
        box.current?.focus();
      } else if (e.key === "Enter" && !onButton) {
        const target = item ?? (list.total.value === 1 ? list.at(0) : undefined);
        if (target) {
          e.preventDefault();
          void open(target, true);
        }
      } else if ((e.key === "+" || e.key === "-") && item && (onRows.current || !inSearch) && !scannerTyping()) {
        e.preventDefault();
        bump(item, e.key === "+" ? 1 : -1);
      } else if ([...e.key].length === 1 && !inSearch && !(onButton && e.key === " ")) {
        box.current?.focus(); // the character lands in the box
        onRows.current = false;
      }
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, []);

  const p = pane.value;
  const total = list.total.value;
  const row = list.at(cursor.value);
  /** Nothing to filter yet, and the empty list has its own way in. */
  const bare = shopIsEmpty.value;
  return (
    <main class={`split ${p ? "has-pane" : ""}`} aria-label="Stock">
      <section class="work">
        <div class="tools">
          <div class="searchbox">
            <Icon name="search" />
            <input
              ref={box}
              type="search"
              role="combobox"
              list={undefined}
              aria-expanded="true"
              aria-haspopup="grid"
              aria-controls="stock-list"
              aria-activedescendant={row ? `row-${row.id}` : undefined}
              aria-label="Search or scan"
              placeholder="Search or scan"
              value={search.value}
              spellcheck={false}
              onInput={(e) => {
                search.value = e.currentTarget.value;
                onRows.current = false;
              }}
            />
          </div>
          {!bare && (
            <Button kind="primary" onClick={() => void add()} title="Ctrl+N">
              <Icon name="plus" />
              Add item
            </Button>
          )}
        </div>
        {!bare && <div class="filters">
          <div class="tabs" role="group" aria-label="Show">
            {FILTERS.map((f) => (
              <button key={f.value} type="button" aria-pressed={filter.value === f.value} onClick={() => (filter.value = f.value)}>
                {f.label} <span class="count">{counts.value ? formatCount(counts.value[f.count]) : ""}</span>
              </button>
            ))}
          </div>
          <div class="refine">
            {categories.value.length > 0 && (
              <Select
                label="Category"
                hideLabel
                value={category.value ?? ""}
                options={[{ value: "", label: "All categories" }, ...categories.value.map((c) => ({ value: c, label: c }))]}
                onChange={(v) => (category.value = v || null)}
              />
            )}
            <Select label="Sort" hideLabel value={sort.value} options={SORTS} onChange={(v) => (sort.value = v)} />
          </div>
        </div>}
        {list.error.value ? (
          <div class="empty">
            <h2>The list could not be loaded</h2>
            <p>{errorText(list.error.value)}</p>
            <Button onClick={() => list.reload()}>Try again</Button>
          </div>
        ) : total === 0 ? (
          <Nothing onAdd={() => void add(/^\d{8,14}$/.test(search.value.trim()) ? search.value.trim() : "")} />
        ) : (
          <VirtualRows
            list={list}
            id="stock-list"
            label="Items"
            rowHeight={ROW}
            cursor={cursor.value}
            onClick={(e) => {
              // A mouse click on a row or its buttons leaves the cursor in the search box.
              if (e.detail > 0 && !(e.target instanceof HTMLInputElement)) box.current?.focus({ preventScroll: true });
            }}
            row={(item, i) => (
              <StockRow
                item={item}
                index={i}
                selected={p?.kind === "item" && p.id === item.id}
                atCursor={cursor.value === i}
                onOpen={() => {
                  cursor.value = i;
                  onRows.current = true;
                  void open(item);
                }}
              />
            )}
          />
        )}
      </section>
      {p && (
        <aside class="pane" aria-label={p.kind === "add" ? "Add item" : "Item"}>
          {p.kind === "add" ? <AddItem key={p.key} barcode={p.barcode} /> : <ItemPane key={p.id} />}
        </aside>
      )}
    </main>
  );
}

function StockRow(p: { item: Item; index: number; selected: boolean; atCursor: boolean; onOpen: () => void }) {
  const { item } = p;
  const live = liveCount(item);
  const n = live.value.value;
  const word = { in_stock: "", low_stock: "Low", out_of_stock: "Out" }[item.status];
  return (
    <div
      role="row"
      id={`row-${item.id}`}
      aria-rowindex={p.index + 1}
      aria-selected={p.selected}
      class={`stock-row ${p.selected ? "selected" : ""} ${p.atCursor ? "cursor" : ""}`}
    >
      <span class="gutter">{p.selected && <Mark size={14} />}</span>
      <div role="gridcell" class="what">
        <button type="button" class="open" tabIndex={-1} onClick={p.onOpen}>
          <span class={`name ${live.error.value || item.brand || item.unit ? "" : "two-lines"}`} title={item.name}>
            {item.name}
          </span>
          {live.error.value ? (
            <span class="sub bad" role="alert">
              {live.error.value}
            </span>
          ) : (
            (item.brand || item.unit) && <span class="sub">{[item.brand, item.unit].filter(Boolean).join(", ")}</span>
          )}
        </button>
      </div>
      <span role="gridcell" class="price">
        {formatMoney(item.price_minor, currency.value)}
      </span>
      <span role="gridcell" class={`status ${item.status}`}>
        {word || <span class="sr">In stock</span>}
      </span>
      <div role="gridcell">
        <Stepper value={n} of={item.name} tabbable={false} onBump={(d) => bump(item, d)} onSet={(v) => setCount(item, v)} />
      </div>
    </div>
  );
}

function Nothing({ onAdd }: { onAdd: () => void }) {
  if (shopIsEmpty.value) {
    return (
      <div class="empty first">
        <div class="empty-label">
          <ShelfLabel name="Your first item" unit="" price={0} currency={currency.value} barcode={null} />
        </div>
        <h2>Nothing in stock yet</h2>
        <p>Scan something from the shelf, or type it in. It takes a name, a price and how many you have.</p>
        <Button kind="primary" onClick={onAdd}>
          Add first item
        </Button>
      </div>
    );
  }
  const text = search.value.trim();
  return (
    <div class="empty">
      <h2>{text ? `Nothing matches “${text}”` : "Nothing here"}</h2>
      <p>
        {text
          ? "Check the spelling, or add it as a new item."
          : filter.value === "low_stock"
            ? "No item is running low."
            : filter.value === "out_of_stock"
              ? "Everything is in stock."
              : filter.value === "recently_added"
                ? "Nothing was added lately."
                : "No item matches this filter."}
      </p>
      <div class="actions">
        {(text || category.value || filter.value !== "all") && (
          <Button
            onClick={() => {
              search.value = "";
              category.value = null;
              filter.value = "all";
            }}
          >
            Show all items
          </Button>
        )}
        {text && (
          <Button kind="primary" onClick={onAdd}>
            Add item
          </Button>
        )}
      </div>
    </div>
  );
}
