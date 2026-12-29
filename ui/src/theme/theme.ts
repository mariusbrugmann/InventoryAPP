import type { SystemTheme, ThemePreference } from "../ipc/client";
import { cssVars, FALLBACK_ACCENT, palette, parseHex, type Rgb } from "./palette";

export function applyTheme(system: SystemTheme, preference: ThemePreference): void {
  const dark = preference === "system" ? system.dark : preference === "dark";
  const accent = parseHex(system.accent ?? "") ?? (parseHex(FALLBACK_ACCENT) as Rgb);
  const root = document.documentElement;
  root.dataset.theme = dark ? "dark" : "light";
  for (const [name, value] of Object.entries(cssVars(palette(accent, dark)))) root.style.setProperty(name, value);
}
