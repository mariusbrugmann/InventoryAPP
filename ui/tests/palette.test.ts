import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { contrast, cssVars, FALLBACK_ACCENT, fromHsl, palette, parseHex, toHsl, type Rgb } from "../src/theme/palette";

// The 48 accents Windows 10 and 11 offer.
const SWATCHES = `FFB900 FF8C00 F7630C CA5010 DA3B01 EF6950 D13438 FF4343 E74856 E81123
EA005E C30052 E3008C BF0077 C239B3 9A0089 0078D7 0063B1 8E8CD8 6B69D6
8764B8 744DA9 B146C2 881798 0099BC 2D7D9A 00B7C3 038387 00B294 018574
00CC6A 10893E 7A7574 5D5A58 68768A 515C6B 567C73 486860 498205 107C10
767676 4C4A48 69797E 4A5459 647C64 525E54 847545 7E735F`.split(/\s+/);

const rgb = (h: string) => parseHex(h) as Rgb;

describe("palette", () => {
  it("covers all 48 accents", () => expect(SWATCHES).toHaveLength(48));

  for (const dark of [true, false]) {
    it(`is readable with every Windows accent, ${dark ? "dark" : "light"}`, () => {
      for (const hex of [...SWATCHES, "000000", "FFFFFF", "FFFF00", "0000FF"]) {
        const p = palette(rgb(hex), dark);
        const at = `${hex} ${dark}`;
        expect(contrast(p.accent, p.bg), `${at} fill`).toBeGreaterThanOrEqual(2.9);
        expect(contrast(p.onAccent, p.accent), `${at} label`).toBeGreaterThanOrEqual(4.5);
        expect(contrast(p.onAccent, p.accentHover), `${at} hover label`).toBeGreaterThanOrEqual(4.5);
        expect(contrast(p.onAccent, p.accentPress), `${at} pressed label`).toBeGreaterThanOrEqual(4.5);
        for (const s of [p.bg, p.surface, p.raised]) {
          expect(contrast(p.text, s), `${at} text`).toBeGreaterThanOrEqual(9);
          for (const k of ["muted", "accentText", "ok", "warn", "bad"] as const)
            expect(contrast(p[k], s), `${at} ${k}`).toBeGreaterThanOrEqual(4.5);
        }
      }
    });
  }

  it("keeps the hue when it moves an accent", () => {
    const navy = rgb("002878");
    expect(Math.abs(toHsl(navy)[0] - toHsl(palette(navy, true).accent)[0])).toBeLessThan(2);
    const yellow = rgb("FFB900");
    expect(toHsl(palette(yellow, false).accent)[2]).toBeLessThan(toHsl(yellow)[2]);
  });

  it("round-trips hsl", () => {
    for (const h of SWATCHES) {
      const c = rgb(h);
      const back = fromHsl(...toHsl(c));
      c.forEach((v, i) => expect(Math.abs(v - back[i]!)).toBeLessThanOrEqual(1));
    }
  });

  it("tokens.css holds the fallback palette", () => {
    const css = readFileSync(new URL("../src/theme/tokens.css", import.meta.url), "utf8");
    const block = (marker: string) => {
      const from = css.indexOf(marker);
      return css.slice(from, css.indexOf("}", from));
    };
    for (const [dark, marker] of [[false, "/* light */"], [true, "/* dark */"]] as const)
      for (const [k, v] of Object.entries(cssVars(palette(rgb(FALLBACK_ACCENT), dark))))
        expect(block(marker), `${k} ${dark}`).toContain(`${k}: ${v};`);
  });
});
