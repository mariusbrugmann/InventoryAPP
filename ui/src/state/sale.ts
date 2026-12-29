// The sale being rung up. Lives outside the screen, so looking something up loses nothing.
import { computed, effect, signal } from "@preact/signals";
import { call, type Item, type PaymentMethod, type Receipt } from "../ipc/client";
import { currency, settings } from "./app";
import { formatPlain, parseMoney } from "../lib/money";

export interface Line {
  item: Item;
  quantity: number;
  /** As typed. */
  price: string;
}

export const lines = signal<Line[]>([]);
export const payment = signal<PaymentMethod>("card");
export const note = signal("");
/** The receipt just issued, until the next sale starts. */
export const issued = signal<Receipt | null>(null);
/** The line changed last, so a scan can be seen landing. */
export const lastLine = signal<string | null>(null);

export const priceOf = (l: Line) => parseMoney(l.price, currency.value.decimals);

/** Null while a price cannot be read. */
export const total = computed(() =>
  lines.value.reduce<number | null>((sum, l) => {
    const p = priceOf(l);
    return sum === null || p === null ? null : sum + p * l.quantity;
  }, 0),
);

/** With other decimals the same text is another price. Untouched prices follow the item, typed ones are asked for again. */
let decimals: number | null = null;
effect(() => {
  const now = settings.value?.currency.decimals ?? null;
  const before = decimals;
  decimals = now;
  if (before === null || now === null || before === now) return;
  const open = lines.peek();
  lines.value = open.map((l) => ({ ...l, price: "" }));
  for (const l of open)
    if (parseMoney(l.price, before) === l.item.price_minor)
      void call("item_get", { id: l.item.id }).then(
        (item) => {
          lines.value = lines.value.map((x) =>
            x.item.id === item.id ? { ...x, item, price: x.price || formatPlain(item.price_minor, now) } : x,
          );
        },
        () => {},
      );
});

export function addLine(item: Item, price: string): void {
  issued.value = null;
  lastLine.value = item.id;
  const at = lines.value.findIndex((l) => l.item.id === item.id);
  lines.value =
    at < 0
      ? [...lines.value, { item, quantity: 1, price }]
      : lines.value.map((l, i) => (i === at ? { ...l, item, quantity: l.quantity + 1 } : l));
}

export function changeLine(id: string, change: Partial<Pick<Line, "quantity" | "price">>): void {
  lines.value = lines.value.map((l) => (l.item.id === id ? { ...l, ...change } : l));
}

export function removeLine(id: string): void {
  lines.value = lines.value.filter((l) => l.item.id !== id);
}

export function clearSale(): void {
  lines.value = [];
  note.value = "";
  lastLine.value = null;
}
