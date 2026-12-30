// The sale being rung up. Lives outside the screen, so looking something up loses nothing.
import { computed, effect, signal } from "@preact/signals";
import type { Item, PaymentMethod, Receipt } from "../ipc/client";
import { currency, settings } from "./app";
import { getItem } from "./stock";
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
      void getItem(l.item.id).then(
        (item) => {
          lines.value = lines.value.map((x) =>
            x.item.id === item.id ? { ...x, item, price: x.price || formatPlain(item.price_minor, now) } : x,
          );
        },
        () => {},
      );
});

const plus = (to: Line[], add: Line): Line[] =>
  to.some((l) => l.item.id === add.item.id)
    ? to.map((l) => (l.item.id === add.item.id ? { ...l, item: add.item, quantity: l.quantity + add.quantity } : l))
    : [...to, add];

/** What was scanned while a receipt is being issued. That receipt no longer changes. */
let held: Line[] | null = null;

export function addLine(item: Item, price: string): void {
  const line = { item, quantity: 1, price };
  if (held) {
    held = plus(held, line);
    return;
  }
  issued.value = null;
  lastLine.value = item.id;
  lines.value = plus(lines.value, line);
}

/** Issues what is on the sale now. Returns the names that went to the next sale, or null when one is already on its way. */
export async function issueSale(create: (lines: Line[], note: string) => Promise<Receipt>): Promise<string[] | null> {
  if (held) return null;
  held = [];
  const sentNote = note.peek();
  try {
    const receipt = await create(lines.peek(), sentNote.trim());
    const next: Line[] = held;
    lines.value = next;
    if (note.peek() === sentNote) note.value = "";
    lastLine.value = next.at(-1)?.item.id ?? null;
    print.value = "none";
    issued.value = receipt;
    return next.map((l) => l.item.name);
  } catch (e) {
    lines.value = (held as Line[]).reduce(plus, lines.peek());
    throw e;
  } finally {
    held = null;
  }
}

/** Printing of the receipt just issued. Kept here, so coming back to Sell does not print it again. */
export const print = signal<"none" | "sending" | "failed" | "done">("none");

export function changeLine(id: string, change: Partial<Pick<Line, "quantity" | "price">>): void {
  if (held) return;
  lines.value = lines.value.map((l) => (l.item.id === id ? { ...l, ...change } : l));
}

export function removeLine(id: string): void {
  if (held) return;
  lines.value = lines.value.filter((l) => l.item.id !== id);
}
