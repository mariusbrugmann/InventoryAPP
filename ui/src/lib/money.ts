// Shows and reads amounts. Every amount is an integer count of minor units (øre, cents).
import type { Currency } from "../ipc/client";

export function groupThousands(digits: string): string {
  return digits.replace(/\B(?=(\d{3})+$)/g, ".");
}

export function formatCount(n: number): string {
  return (n < 0 ? "-" : "") + groupThousands(String(Math.abs(n)));
}

/** `123456` -> `1.234,56`, the same separators the receipt prints. */
export function formatPlain(minor: number, decimals: number): string {
  const digits = String(Math.abs(minor)).padStart(decimals + 1, "0");
  const whole = groupThousands(digits.slice(0, digits.length - decimals));
  const rest = decimals > 0 ? "," + digits.slice(-decimals) : "";
  return (minor < 0 ? "-" : "") + whole + rest;
}

export function formatMoney(minor: number, c: Currency): string {
  const n = formatPlain(minor, c.decimals);
  if (!c.symbol) return `${n} ${c.code}`;
  if (c.position === "after") return `${n} ${c.symbol}`;
  return n.startsWith("-") ? `-${c.symbol}${n.slice(1)}` : `${c.symbol}${n}`;
}

/**
 * Reads what a person types: `18,95`, `18.95`, `1.234,56`, `1,234.56`, `1.234`.
 * One separator followed by exactly three digits groups thousands, unless the currency
 * itself has three decimals. Returns null when it is not an amount.
 */
export function parseMoney(text: string, decimals: number): number | null {
  const s = text.replace(/[\s\u00a0\u202f'’]/g, "");
  if (!/^\d*(?:[.,]\d*)*$/.test(s) || !/\d/.test(s)) return null;
  const last = Math.max(s.lastIndexOf(","), s.lastIndexOf("."));
  let whole = s;
  let frac = "";
  if (last >= 0) {
    const sep = s[last] as string;
    const tail = s.slice(last + 1);
    const repeated = s.indexOf(sep) !== last;
    const groups = repeated || (tail.length === 3 && decimals !== 3);
    if (!groups) {
      whole = s.slice(0, last);
      frac = tail;
    }
  }
  if (/[.,]/.test(whole)) {
    const seps = new Set(whole.match(/[.,]/g));
    if (seps.size > 1 || !/^\d{1,3}([.,]\d{3})+$/.test(whole)) return null;
    if (frac && seps.has(s[last] as string)) return null;
    whole = whole.replace(/[.,]/g, "");
  }
  if (frac.length > decimals) return null;
  const minor = Number((whole || "0") + frac.padEnd(decimals, "0"));
  return Number.isSafeInteger(minor) ? minor : null;
}

/** Whole units only. */
export function parseCount(text: string): number | null {
  const s = text.trim().replace(/^[−–]/, "-");
  if (!/^-?\d{1,9}$/.test(s)) return null;
  return Number(s) || 0;
}

/** Percent as typed (`25`, `12,5`) to basis points. */
export function parsePercent(text: string): number | null {
  const bp = parseMoney(text.replace("%", ""), 2);
  return bp !== null && bp <= 10000 ? bp : null;
}

export function formatPercent(bp: number): string {
  return formatPlain(bp, 2).replace(/,00$|0$/, "");
}
