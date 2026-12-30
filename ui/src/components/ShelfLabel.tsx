import type { Currency } from "../ipc/client";
import { formatPlain } from "../lib/money";
import { Barcode } from "./Barcode";

/** The paper label, sitting in the price rail of a shelf. */
export function ShelfLabel(p: { name: string; unit: string; price: number | null; currency: Currency; barcode: string | null; ratio?: number }) {
  const { symbol, code, position } = p.currency;
  const sign = <span class="sign">{symbol || code}</span>;
  return (
    <div class="rail">
      <div class="label" style={{ aspectRatio: String(p.ratio ?? 5 / 3) }}>
        <p class="label-name">{p.name}</p>
        <div class="label-foot">
          <div class="label-bars">{p.barcode ? <Barcode value={p.barcode} /> : null}</div>
          <div class="label-price">
            <span class="label-unit">{p.unit}</span>
            {p.price !== null && (
              <strong>
                {position === "before" && sign}
                {formatPlain(p.price, p.currency.decimals)}
                {position === "after" && sign}
              </strong>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
