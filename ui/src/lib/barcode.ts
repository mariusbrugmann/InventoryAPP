// Turns a barcode value into bars. Module widths follow the GS1 and ISO 15417 tables.

const L = ["0001101", "0011001", "0010011", "0111101", "0100011", "0110001", "0101111", "0111011", "0110111", "0001011"];
const PARITY = ["LLLLLL", "LLGLGG", "LLGGLG", "LLGGGL", "LGLLGG", "LGGLLG", "LGGGLL", "LGLGLG", "LGLGGL", "LGGLGL"];

const invert = (s: string) => s.replace(/[01]/g, (c) => (c === "0" ? "1" : "0"));
const reverse = (s: string) => [...s].reverse().join("");
const R = L.map(invert);
const G = R.map(reverse);

function checkDigit(body: string): number {
  let sum = 0;
  [...body].reverse().forEach((c, i) => (sum += Number(c) * (i % 2 === 0 ? 3 : 1)));
  return (10 - (sum % 10)) % 10;
}

export function isGtin(code: string): boolean {
  return /^(\d{8}|\d{12}|\d{13}|\d{14})$/.test(code) && checkDigit(code.slice(0, -1)) === Number(code.slice(-1));
}

/** 95 modules as `0`/`1`, or null when the value is not a valid EAN-13 (UPC-A counts as one). */
export function ean13(value: string): string | null {
  const v = value.length === 12 ? "0" + value : value;
  if (v.length !== 13 || !isGtin(v)) return null;
  const d = [...v].map(Number);
  const parity = PARITY[d[0]!]!;
  const left = d.slice(1, 7).map((n, i) => (parity[i] === "L" ? L[n] : G[n])).join("");
  const right = d.slice(7).map((n) => R[n]).join("");
  return `101${left}01010${right}101`;
}

/** 67 modules. */
export function ean8(value: string): string | null {
  if (value.length !== 8 || !isGtin(value)) return null;
  const d = [...value].map(Number);
  return `101${d.slice(0, 4).map((n) => L[n]).join("")}01010${d.slice(4).map((n) => R[n]).join("")}101`;
}

const C128 =
  "212222 222122 222221 121223 121322 131222 122213 122312 132212 221213 221312 231212 112232 122132 122231 113222 123122 123221 223211 221132 221231 213212 223112 312131 311222 321122 321221 312212 322112 322211 212123 212321 232121 111323 131123 131321 112313 132113 132311 211313 231113 231311 112133 112331 132131 113123 113321 133121 313121 211331 231131 213113 213311 213131 311123 311321 331121 312113 312311 332111 314111 221411 431111 111224 111422 121124 121421 141122 141221 112214 112412 122114 122411 142112 142211 241211 221114 413111 241112 134111 111242 121142 121241 114212 124112 124211 411212 421112 421211 212141 214121 412121 111143 111341 131141 114113 114311 411113 411311 113141 114131 311141 411131 211412 211214 211232 2331112".split(" ");

/** Code 128, set C for even runs of digits and set B for other printable ASCII. */
export function code128(value: string): string | null {
  if (!value || value.length > 48 || /[^\x20-\x7e]/.test(value)) return null;
  const digits = /^(\d\d)+$/.test(value);
  const codes = digits
    ? [105, ...(value.match(/\d\d/g) as string[]).map(Number)]
    : [104, ...[...value].map((c) => c.charCodeAt(0) - 32)];
  const check = codes.reduce((sum, c, i) => sum + c * Math.max(1, i), 0) % 103;
  return [...codes, check, 106]
    .map((c) => [...C128[c]!].map((w, i) => (i % 2 === 0 ? "1" : "0").repeat(Number(w))).join(""))
    .join("");
}

export interface Bars {
  kind: "ean13" | "ean8" | "code128";
  modules: string;
}

export function bars(value: string): Bars | null {
  const e13 = ean13(value);
  if (e13) return { kind: "ean13", modules: e13 };
  const e8 = ean8(value);
  if (e8) return { kind: "ean8", modules: e8 };
  const c = code128(value);
  return c ? { kind: "code128", modules: c } : null;
}

/** Runs of dark modules, for drawing. */
export function darkRuns(modules: string): Array<{ x: number; w: number }> {
  return [...modules.matchAll(/1+/g)].map((m) => ({ x: m.index, w: m[0].length }));
}
