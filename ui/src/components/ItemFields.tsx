import { currency, store } from "../state/app";
import type { Draft, DraftErrors, DraftField } from "../state/draft";
import { categories } from "../state/stock";
import { formatPercent } from "../lib/money";
import { Field } from "./controls";

export function ItemFields(p: {
  draft: Draft;
  errors: DraftErrors;
  filled?: ReadonlySet<DraftField>;
  onInput: (field: DraftField, value: string) => void;
  skipBarcode?: boolean;
  nameRef?: { current: HTMLInputElement | null };
  priceRef?: { current: HTMLInputElement | null };
}) {
  const c = currency.value;
  const f = (field: DraftField, label: string) => ({
    label,
    value: p.draft[field],
    error: p.errors[field],
    filled: p.filled?.has(field) ?? false,
    onInput: (v: string) => p.onInput(field, v),
  });
  return (
    <>
      <Field {...f("name", "Name")} {...(p.nameRef && { inputRef: p.nameRef })} />
      <div class="pair">
        <Field {...f("price", "Price")} numeric suffix={c.symbol || c.code} {...(p.priceRef && { inputRef: p.priceRef })} />
        <Field {...f("unit", "Size or unit")} placeholder="500 g" />
      </div>
      <div class="pair">
        <Field {...f("brand", "Brand")} />
        <Field {...f("category", "Category")} list={categories.value} />
      </div>
      {!p.skipBarcode && <Field {...f("barcode", "Barcode")} />}
      <div class="pair">
        <Field {...f("low", "Low stock at")} numeric placeholder={String(store.value.default_low_stock_threshold)} />
        <Field {...f("tax", "VAT")} numeric suffix="%" placeholder={formatPercent(store.value.default_tax_rate_bp)} />
      </div>
      <Field {...f("sku", "Item number")} placeholder="Made for you if empty" />
    </>
  );
}
