import { describe, expect, it } from "vitest";
import { bars, code128, darkRuns, ean13, ean8, isGtin } from "../src/lib/barcode";

describe("barcode", () => {
  it("checks digits", () => {
    expect(isGtin("5901234123457")).toBe(true);
    expect(isGtin("5901234123458")).toBe(false);
    expect(isGtin("96385074")).toBe(true);
  });
  it("draws EAN-13 as published", () => {
    expect(ean13("5901234123457")).toBe(
      "10100010110100111011001100100110111101001110101010110011011011001000010101110010011101000100101");
    expect(ean13("5901234123457")).toHaveLength(95);
    expect(ean13("5901234123450")).toBeNull();
    expect(ean13("036000291452")).toBe(ean13("0036000291452"));
  });
  it("draws EAN-8", () => {
    expect(ean8("96385074")).toBe("1010001011010111101111010110111010101001110111001010001001011100101");
  });
  it("draws Code 128", () => {
    // "A" in set B: start 104, 33, check 34, stop
    expect(code128("A")).toBe("11010010000" + "10100011000" + "10001011000" + "1100011101011");
    expect(code128("1234")!.length).toBe(11 * 4 + 13);
    expect(code128("kølle")).toBeNull();
  });
  it("picks a symbology", () => {
    expect(bars("5901234123457")?.kind).toBe("ean13");
    expect(bars("K7-00042")?.kind).toBe("code128");
    expect(bars("")).toBeNull();
    expect(darkRuns("0110100")).toEqual([{ x: 1, w: 2 }, { x: 4, w: 1 }]);
  });
});
