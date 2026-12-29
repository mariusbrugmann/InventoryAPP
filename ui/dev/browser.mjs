// What the browser checks share: a page, the backend behind it, and how a person or a scanner types.
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { createRequire } from "node:module";
const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT ?? "playwright");

export const BASE = process.env.BASE ?? "http://127.0.0.1:4791";
/** Set BASE to run against a dev host in place of the fixture. */
export const REAL = Boolean(process.env.BASE);
export const post = async (path, body) =>
  (await fetch(BASE + path, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) })).json();
export const ipc = (name, args = {}) => post(`/ipc/${name}`, args);
export const list = (over = {}) => ipc("inventory_list", { filter: "all", search: "", category: null, sort: "name", limit: 100, offset: 0, ...over });

export const browser = await chromium.launch();
export const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
page.setDefaultTimeout(5000);
const errors = [];
page.on("pageerror", (e) => errors.push(e.stack));
const outside = [];
page.on("request", (r) => !r.url().startsWith(BASE) && !/^(data|blob):/.test(r.url()) && outside.push(r.url()));

let passed = 0;
let failed = 0;
/** Stops at the first failure, because steps build on each other. KEEP_GOING=1 runs them all. */
export async function check(name, fn) {
  if (process.env.ONLY && !name.includes(process.env.ONLY)) return;
  try {
    await fn();
    passed++;
    console.log("ok  ", name);
  } catch (e) {
    failed++;
    console.log("FAIL", name, "\n    ", String(e.stack ?? e).split("\n").slice(0, 7).join("\n     "));
    mkdirSync("/tmp/smoke", { recursive: true });
    await page.screenshot({ path: `/tmp/smoke/${name.replace(/\W+/g, "-")}.png` });
    if (!process.env.KEEP_GOING) await finish();
  }
}
async function finish() {
  await browser.close();
  console.log(`${passed} passed, ${failed} failed`);
  process.exit(failed ? 1 : 0);
}
export async function done() {
  await check("no page errors, nothing fetched from outside", () => {
    assert.deepEqual(errors, []);
    assert.deepEqual(outside, []);
  });
  await finish();
}

export const until = async (what, fn) => {
  for (let i = 0; i < 40; i++) {
    if (await fn()) return;
    await page.waitForTimeout(100);
  }
  throw new Error(`never happened: ${what}`);
};
export const nav = (t) => page.locator(".topbar").getByRole("button", { name: t, exact: true }).click();
/** Slow enough not to look like a scanner. */
export const human = (text) => page.keyboard.type(text, { delay: 100 });
export const scan = async (code, end = "Enter") => {
  for (const c of code) await page.keyboard.press(c);
  await page.keyboard.press(end);
};
export const row = (name) => page.locator(".stock-row", { has: page.getByText(name, { exact: true }) });
export const count = (name) => row(name).getByRole("textbox").inputValue();
export const searchBox = () => page.getByRole("combobox").first();
export const focusIsSearch = () => page.evaluate(() => document.activeElement?.getAttribute("type") === "search");
