import { describe, expect, it } from "vitest";
import type { Currency } from "../src/ipc/client";
import { formatMoney, formatPercent, formatPlain, parseCount, parseMoney, parsePercent } from "../src/lib/money";

const kr: Currency = { code: "DKK", symbol: "kr", decimals: 2, position: "after" };

describe("money", () => {
  it("formats like the receipt does", () => {
    expect(formatMoney(123456, kr)).toBe("1.234,56 kr");
    expect(formatMoney(-5, kr)).toBe("-0,05 kr");
    expect(formatMoney(100_000_000, kr)).toBe("1.000.000,00 kr");
    expect(formatMoney(-1050, { code: "USD", symbol: "$", decimals: 2, position: "before" })).toBe("-$10,50");
    expect(formatMoney(1500, { code: "ISK", symbol: "", decimals: 0, position: "after" })).toBe("1.500 ISK");
  });

  it.each([
    ["18,95", 1895], ["18.95", 1895], ["18", 1800], ["18,9", 1890], ["18,", 1800], [",5", 50], ["0", 0],
    ["1.234,56", 123456], ["1,234.56", 123456], ["1.234", 123400], ["1 234,50", 123450], ["1.234.567", 123456700],
    ["1.234.567,8", 123456780],
  ])("reads %s", (text, minor) => expect(parseMoney(text, 2)).toBe(minor));

  it.each(["", ",", "abc", "-5", "1,2345", "1.23.45", "12.34,56", "1,2,3", "1.234.56", "1.234,567,8", "99999999999999999"])("refuses %s", (text) =>
    expect(parseMoney(text, 2)).toBeNull());

  it("follows the number of decimals", () => {
    expect(parseMoney("1500", 0)).toBe(1500);
    expect(parseMoney("1.500", 0)).toBe(1500);
    expect(parseMoney("15,5", 0)).toBeNull();
    expect(parseMoney("1,234", 3)).toBe(1234);
  });

  it("reads back what it shows", () => {
    for (const d of [0, 2, 3]) for (const n of [0, 1, 99, 100, 1895, 123456, 98765432]) expect(parseMoney(formatPlain(n, d), d)).toBe(n);
  });

  it("reads counts and percentages", () => {
    expect(parseCount(" 24 ")).toBe(24);
    expect(parseCount("-3")).toBe(-3);
    expect(parseCount("-0")).toBe(0);
    expect(parseCount("2,5")).toBeNull();
    expect(parseCount("")).toBeNull();
    expect(parsePercent("25")).toBe(2500);
    expect(parsePercent("12,5 %")).toBe(1250);
    expect(parsePercent("101")).toBeNull();
    expect(formatPercent(2500)).toBe("25");
    expect(formatPercent(1250)).toBe("12,5");
    expect(formatPercent(0)).toBe("0");
  });
});
