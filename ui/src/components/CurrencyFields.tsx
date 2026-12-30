import { useState } from "preact/hooks";
import type { Currency } from "../ipc/client";
import { formatMoney } from "../lib/money";
import { Choice, Field, Select } from "./controls";

export const PRESETS: Currency[] = [
  { code: "DKK", symbol: "kr", decimals: 2, position: "after" },
  { code: "SEK", symbol: "kr", decimals: 2, position: "after" },
  { code: "NOK", symbol: "kr", decimals: 2, position: "after" },
  { code: "EUR", symbol: "€", decimals: 2, position: "after" },
];
const same = (a: Currency, b: Currency) =>
  a.code === b.code && a.symbol === b.symbol && a.decimals === b.decimals && a.position === b.position;

export const currencyProblem = (c: Currency): string | null => (/^[A-Z]{3}$/.test(c.code) ? null : "Use the three-letter code, like USD");

export function CurrencyFields({ value, onChange }: { value: Currency; onChange: (c: Currency) => void }) {
  const preset = PRESETS.find((p) => same(p, value));
  const [custom, setCustom] = useState(!preset);
  const chosen = custom ? "custom" : (preset?.code ?? "custom");
  return (
    <>
      <Choice
        label="Currency"
        value={chosen}
        options={[...PRESETS.map((p) => ({ value: p.code, label: p.code })), { value: "custom", label: "Other" }]}
        onChange={(code) => {
          const p = PRESETS.find((x) => x.code === code);
          setCustom(!p);
          onChange(p ?? { code: "", symbol: "", decimals: 2, position: "before" });
        }}
      />
      {custom && (
        <>
          <div class="pair">
            <Field
              label="Code"
              placeholder="USD"
              maxLength={3}
              autoFocus
              value={value.code}
              error={value.code.length === 3 ? currencyProblem(value) : null}
              onInput={(code) => onChange({ ...value, code: code.toUpperCase() })}
            />
            <Field label="Symbol" placeholder="$" maxLength={4} value={value.symbol} onInput={(symbol) => onChange({ ...value, symbol })} />
          </div>
          <div class="pair">
            <Select
              label="Symbol goes"
              value={value.position}
              options={[
                { value: "before", label: "Before the amount" },
                { value: "after", label: "After the amount" },
              ]}
              onChange={(position) => onChange({ ...value, position })}
            />
            <Select
              label="Decimals"
              value={String(value.decimals)}
              options={["0", "2", "3"].map((d) => ({ value: d, label: d }))}
              onChange={(d) => onChange({ ...value, decimals: Number(d) })}
            />
          </div>
          <p class="note">Amounts will look like {formatMoney(123450 * 10 ** Math.max(0, value.decimals - 2), value)}</p>
        </>
      )}
    </>
  );
}
