// The sale being rung up. Lives outside the screen, so looking something up loses nothing.
import { computed, signal } from "@preact/signals";
import type { Item, PaymentMethod, Receipt } from "../ipc/client";
import { currency } from "./app";
import { parseMoney } from "../lib/money";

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
