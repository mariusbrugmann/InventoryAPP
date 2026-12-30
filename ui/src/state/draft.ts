// The editable copy of an item: what is typed, and whether it can be saved.
import type { Item, ItemDraft } from "../ipc/client";
import { formatPercent, formatPlain, parseCount, parseMoney, parsePercent } from "../lib/money";

export interface Draft {
  name: string;
  price: string;
  barcode: string;
  brand: string;
  category: string;
  unit: string;
  sku: string;
  tax: string;
  low: string;
}
export type DraftField = keyof Draft;

export const emptyDraft: Draft = { name: "", price: "", barcode: "", brand: "", category: "", unit: "", sku: "", tax: "", low: "" };

export function draftOf(item: Item, decimals: number): Draft {
  return {
    name: item.name,
    price: formatPlain(item.price_minor, decimals),
    barcode: item.barcode ?? "",
    brand: item.brand,
    category: item.category,
    unit: item.unit,
    sku: item.sku,
    tax: item.tax_rate_bp === null ? "" : formatPercent(item.tax_rate_bp),
    low: item.low_stock_threshold === null ? "" : String(item.low_stock_threshold),
  };
}

export type DraftErrors = Partial<Record<DraftField, string>>;

export function readDraft(d: Draft, decimals: number): { value: ItemDraft } | { errors: DraftErrors } {
  const errors: DraftErrors = {};
  const price = parseMoney(d.price, decimals);
  const tax = d.tax.trim() ? parsePercent(d.tax) : null;
  const low = d.low.trim() ? parseCount(d.low) : null;
  if (!d.name.trim()) errors.name = "Type a name so you can find it again";
  if (price === null)
    errors.price = d.price.trim() ? `Type an amount like ${formatPlain(1895 * 10 ** Math.max(0, decimals - 2), decimals)}` : "Type a price. 0 is fine";
  if (d.tax.trim() && tax === null) errors.tax = "Type a percentage from 0 to 100, like 25";
  if (d.low.trim() && (low === null || low < 0)) errors.low = "Type a whole number, 0 or more";
  if (price === null || Object.keys(errors).length) return { errors };
  return {
    value: {
      name: d.name.trim(),
      sku: d.sku.trim(),
      barcode: d.barcode.trim() || null,
      brand: d.brand.trim(),
      category: d.category.trim(),
      unit: d.unit.trim(),
      price_minor: price,
      tax_rate_bp: tax,
      low_stock_threshold: low,
    },
  };
}

/** A typed price means something else once the currency has other decimals, so it is asked for again. */
export const forDecimals = (kept: { draft: Draft; decimals: number }, decimals: number): Draft =>
  kept.decimals === decimals ? kept.draft : { ...kept.draft, price: "" };

/** Names the backend uses for a field at fault. */
export function draftField(backend: string | null): DraftField | null {
  const map: Record<string, DraftField> = { price_minor: "price", tax_rate_bp: "tax", low_stock_threshold: "low" };
  const f = (backend && (map[backend] ?? backend)) as DraftField | null;
  return f && f in emptyDraft ? f : null;
}
