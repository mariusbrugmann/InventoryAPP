// What to say before the shop's currency changes. The backend does the converting.
import type { Currency } from "../ipc/client";
import { formatMoney } from "./money";

/** One price at each number of decimals, as it reads after a change. */
const EXAMPLE: Record<number, Record<number, [string, string]>> = {
  3: { 2: ["49,505", "49,51"], 0: ["49,500", "50"] },
  2: { 3: ["49,50", "49,500"], 0: ["49,50", "50"] },
  0: { 2: ["50", "50,00"], 3: ["50", "50,000"] },
};
const SAMPLE: Record<number, number> = { 0: 50, 2: 4950, 3: 49500 };

const renamed = (from: Currency, to: Currency) => from.code !== to.code || from.symbol !== to.symbol;

/** The question to ask first, or null when no price changes. */
export function decimalsQuestion(from: Currency, to: Currency): { title: string; body: string; confirm: string } | null {
  if (from.decimals === to.decimals) return null;
  const example = EXAMPLE[from.decimals]?.[to.decimals];
  return {
    title: `Convert every price from ${from.decimals} to ${to.decimals} decimals?`,
    body: [
      example && `${example[0]} becomes ${example[1]}.`,
      renamed(from, to) && "Amounts are not exchanged at any rate.",
      "Issued receipts do not change.",
    ]
      .filter(Boolean)
      .join(" "),
    confirm: "Convert prices",
  };
}

/** Beside the fields while only the name of the money changes. */
export function currencyHint(from: Currency, to: Currency): string | null {
  if (from.decimals !== to.decimals || !renamed(from, to) || !/^[A-Z]{3}$/.test(to.code)) return null;
  const n = SAMPLE[from.decimals];
  const example = n === undefined ? "" : ` ${formatMoney(n, from)} becomes ${formatMoney(n, to)}.`;
  return `The numbers stay the same, nothing is exchanged.${example}`;
}
