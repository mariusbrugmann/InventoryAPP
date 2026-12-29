// The palette rule from AI Rewriter: surfaces take a few percent of the Windows accent, and
// accent fills move lighter or darker until they, and the text on them, can be read.

export type Rgb = readonly [number, number, number];

export function parseHex(hex: string): Rgb | null {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m?.[1]) return null;
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

export const toHex = (c: Rgb): string => "#" + c.map((v) => v.toString(16).padStart(2, "0")).join("");

export function mix(a: Rgb, b: Rgb, t: number): Rgb {
  const m = (x: number, y: number) => Math.round(x + (y - x) * t);
  return [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])];
}

function luminance(c: Rgb): number {
  const f = (v: number) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]);
}

/** WCAG contrast ratio, 1 to 21. */
export function contrast(a: Rgb, b: Rgb): number {
  const la = luminance(a);
  const lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

export function toHsl(c: Rgb): [number, number, number] {
  const [r, g, b] = [c[0] / 255, c[1] / 255, c[2] / 255];
  const mx = Math.max(r, g, b);
  const mn = Math.min(r, g, b);
  const l = (mx + mn) / 2;
  const d = mx - mn;
  if (d < 1e-6) return [0, 0, l];
  const s = l > 0.5 ? d / (2 - mx - mn) : d / (mx + mn);
  const h = mx === r ? (g - b) / d + (g < b ? 6 : 0) : mx === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [h * 60, s, l];
}

export function fromHsl(h: number, s: number, l: number): Rgb {
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const hp = (((h % 360) + 360) % 360) / 60;
  const x = c * (1 - Math.abs((hp % 2) - 1));
  const table = [[c, x, 0], [x, c, 0], [0, c, x], [0, x, c], [x, 0, c], [c, 0, x]] as const;
  const [r, g, b] = table[Math.min(5, Math.floor(hp))]!;
  const m = l - c / 2;
  const q = (v: number) => Math.min(255, Math.max(0, Math.round((v + m) * 255)));
  return [q(r), q(g), q(b)];
}

function withLightness(c: Rgb, l: number): Rgb {
  const [h, s] = toHsl(c);
  return fromHsl(h, s, Math.min(1, Math.max(0, l)));
}

/** Moves `c` lighter or darker until it reaches `min` against every colour in `on`. */
function readable(c: Rgb, on: Rgb[], min: number, lighter: boolean): Rgb {
  let l = toHsl(c)[2];
  let out = c;
  for (let i = 0; i < 100 && on.some((bg) => contrast(out, bg) < min); i++) {
    l += lighter ? 0.01 : -0.01;
    if (l < 0 || l > 1) break;
    out = withLightness(c, l);
  }
  return out;
}

const WHITE: Rgb = [255, 255, 255];
const BLACK: Rgb = [0, 0, 0];
const INK: Rgb = [20, 20, 26];

/** Used when Windows reports no accent. */
export const FALLBACK_ACCENT = "#0078d4";

export interface Palette {
  /** The accent as Windows reports it. Only the mark uses it. */
  raw: Rgb;
  markFrom: Rgb;
  markTo: Rgb;
  bg: Rgb;
  /** Inputs and floating panels. */
  surface: Rgb;
  /** Selected rows, pressed segments, the shelf rail. */
  raised: Rgb;
  text: Rgb;
  muted: Rgb;
  accent: Rgb;
  accentHover: Rgb;
  accentPress: Rgb;
  onAccent: Rgb;
  /** Accent as text or icon ink on any surface. */
  accentText: Rgb;
  ok: Rgb;
  warn: Rgb;
  bad: Rgb;
}

export function palette(raw: Rgb, dark: boolean): Palette {
  const bg = dark ? mix([18, 18, 22], raw, 0.07) : mix([246, 246, 249], raw, 0.06);
  const surface = dark ? mix(bg, WHITE, 0.045) : mix(bg, WHITE, 0.7);
  const raised = dark ? mix(bg, WHITE, 0.09) : mix(bg, BLACK, 0.055);
  const all = [bg, surface, raised];

  const label = (c: Rgb) => (contrast(c, WHITE) >= contrast(c, INK) ? WHITE : INK);
  let accent = readable(raw, [bg], 3, dark);
  let l = toHsl(accent)[2];
  for (let i = 0; i < 70 && contrast(accent, label(accent)) < 4.5; i++) {
    l += dark ? 0.01 : -0.01;
    if (l < 0 || l > 1) break;
    accent = withLightness(raw, l);
  }
  const onAccent = label(accent);
  // Hover moves away from the label colour, so its contrast only grows.
  const away = (by: number) => withLightness(accent, toHsl(accent)[2] + (onAccent === WHITE ? -by : by));
  const accentHover = away(0.06);
  const accentPress = away(0.12);

  const ink = (c: Rgb) => readable(c, all, 4.5, dark);
  return {
    raw,
    markFrom: mix(raw, WHITE, 0.16),
    markTo: mix(raw, BLACK, 0.2),
    bg,
    surface,
    raised,
    text: dark ? [236, 236, 242] : [28, 28, 34],
    muted: ink(dark ? [150, 150, 166] : [98, 98, 112]),
    accent,
    accentHover,
    accentPress,
    onAccent,
    accentText: ink(accent),
    ok: ink(dark ? [110, 231, 160] : [16, 108, 50]),
    warn: ink(dark ? [240, 178, 84] : [138, 82, 0]),
    bad: ink(dark ? [255, 138, 138] : [176, 28, 28]),
  };
}

/** Names match the custom properties in tokens.css. */
export function cssVars(p: Palette): Record<string, string> {
  return {
    "--mark-from": toHex(p.markFrom),
    "--mark-to": toHex(p.markTo),
    "--bg": toHex(p.bg),
    "--surface": toHex(p.surface),
    "--raised": toHex(p.raised),
    "--text": toHex(p.text),
    "--muted": toHex(p.muted),
    "--accent": toHex(p.accent),
    "--accent-hover": toHex(p.accentHover),
    "--accent-press": toHex(p.accentPress),
    "--on-accent": toHex(p.onAccent),
    "--accent-text": toHex(p.accentText),
    "--ok": toHex(p.ok),
    "--warn": toHex(p.warn),
    "--bad": toHex(p.bad),
  };
}
