import { describe, expect, it } from "vitest";
import type { Currency } from "../src/ipc/client";
import { currencyHint, decimalsQuestion } from "../src/lib/currencyChange";

const dkk: Currency = { code: "DKK", symbol: "kr", decimals: 2, position: "after" };
const eur: Currency = { ...dkk, code: "EUR", symbol: "€" };

describe("changing currency", () => {
  it("asks only when the decimals change", () => {
    expect(decimalsQuestion(dkk, eur)).toBeNull();
    const q = decimalsQuestion(dkk, { ...dkk, decimals: 0 });
    expect(q?.title).toBe("Convert every price from 2 to 0 decimals?");
    expect(q?.body).toBe("49,50 becomes 50. Issued receipts do not change.");
    for (const from of [0, 2, 3]) for (const to of [0, 2, 3]) if (from !== to) expect(decimalsQuestion({ ...dkk, decimals: from }, { ...dkk, decimals: to })?.body).toMatch(/^\d/);
  });

  it("says that a new name exchanges nothing", () => {
    expect(currencyHint(dkk, eur)).toBe("The numbers stay the same, nothing is exchanged. 49,50 kr becomes 49,50 €.");
    expect(currencyHint(dkk, dkk)).toBeNull();
    expect(currencyHint(dkk, { ...eur, code: "" })).toBeNull();
    expect(currencyHint(dkk, { ...eur, decimals: 0 })).toBeNull();
  });
});
