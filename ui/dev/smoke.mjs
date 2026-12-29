// Drives the app in a real browser, from first launch to a voided receipt.
//   npm run fixture   then   node dev/smoke.mjs
//   BASE=http://127.0.0.1:4790 node dev/smoke.mjs     against a dev host with an empty data folder
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { createRequire } from "node:module";
const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT ?? "playwright");

const BASE = process.env.BASE ?? "http://127.0.0.1:4791";
const REAL = Boolean(process.env.BASE);
const post = async (path, body) => (await fetch(BASE + path, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) })).json();
const ipc = (name, args = {}) => post(`/ipc/${name}`, args);
const list = (over = {}) => ipc("inventory_list", { filter: "all", search: "", category: null, sort: "name", limit: 100, offset: 0, ...over });

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
page.setDefaultTimeout(5000);
const errors = [];
page.on("pageerror", (e) => errors.push(e.stack));
const outside = [];
page.on("request", (r) => !r.url().startsWith(BASE) && !/^(data|blob):/.test(r.url()) && outside.push(r.url()));

const only = process.env.ONLY;
let passed = 0;
let failed = 0;
async function check(name, fn) {
  if (only && !name.includes(only)) return;
  try {
    await fn();
    passed++;
    console.log("ok  ", name);
  } catch (e) {
    failed++;
    console.log("FAIL", name, "\n    ", String(e.stack ?? e).split("\n").slice(0, 7).join("\n     "));
    mkdirSync("/tmp/smoke", { recursive: true });
    await page.screenshot({ path: `/tmp/smoke/${name.replace(/\W+/g, "-")}.png` });
    await browser.close(); // the steps build on each other
    process.exit(1);
  }
}
const until = async (what, fn) => {
  for (let i = 0; i < 40; i++) {
    if (await fn()) return;
    await page.waitForTimeout(100);
  }
  throw new Error(`never happened: ${what}`);
};
const nav = (t) => page.locator(".topbar").getByRole("button", { name: t, exact: true }).click();
const human = (text) => page.keyboard.type(text, { delay: 100 });
const scan = async (code, end = "Enter") => {
  for (const c of code) await page.keyboard.press(c);
  await page.keyboard.press(end);
};
const row = (name) => page.locator(".stock-row", { has: page.getByText(name, { exact: true }) });
const count = (name) => row(name).getByRole("textbox").inputValue();
const searchBox = () => page.getByRole("combobox").first();
const focusIsSearch = () => page.evaluate(() => document.activeElement?.getAttribute("type") === "search");

if (!REAL) await post("/fixture/reset", { setup: false, items: 0, printer: false });
await page.goto(BASE);
const EAN = "5701234567899";

await check("setup: keyboard only, Back keeps what was typed", async () => {
  await page.getByRole("heading", { name: "What is your shop called?" }).waitFor();
  await page.keyboard.press("Enter");
  await page.getByText("Type the name customers know").waitFor();
  await human("Hjørnet");
  await page.keyboard.press("Enter");
  await page.getByRole("heading", { name: "Where should" }).waitFor();
  await page.getByRole("button", { name: "Back" }).click();
  assert.equal(await page.getByLabel("Shop name").inputValue(), "Hjørnet");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(100);
  await page.keyboard.press("Enter");
  await page.getByRole("heading", { name: "How do your prices" }).waitFor();
  assert.equal(await page.getByLabel("Usual VAT rate").inputValue(), "25");
  await page.getByText("EUR").click();
  assert.equal(await page.getByLabel("Usual VAT rate").inputValue(), "0");
  await page.getByText("DKK").click();
  await page.keyboard.press("Enter");
  await page.getByRole("heading", { name: "running low" }).waitFor();
  await page.keyboard.press("Enter");
  await page.getByRole("heading", { name: "Printer and phone" }).waitFor();
  await page.keyboard.press("Enter");
  await page.getByRole("heading", { name: "Nothing in stock yet" }).waitFor();
  const { settings } = await ipc("boot");
  assert.equal(settings.store_name, "Hjørnet");
  assert.equal(settings.default_tax_rate_bp, 2500);
});

await check("add: scan with nothing in stock opens Add with the barcode and leaves search empty", async () => {
  await scan(EAN);
  await page.getByRole("heading", { name: "Add item" }).waitFor();
  assert.equal(await page.getByLabel("Barcode", { exact: true }).inputValue(), EAN);
  assert.equal(await searchBox().inputValue(), "");
  await page.locator(".label .barcode.ean13").waitFor();
  await page.getByLabel("Name", { exact: true }).fill("Havregryn");
  await page.getByLabel("Price", { exact: true }).fill("18,95");
  await page.getByLabel("How many you have").fill("24");
  await page.getByRole("button", { name: "Save item" }).click();
  await row("Havregryn").waitFor();
  assert.equal(await count("Havregryn"), "24");
  const [item] = (await list()).items;
  assert.equal(item.price_minor, 1895);
  assert.equal(item.barcode, EAN);
});

await check("add: save and add another starts an empty form", async () => {
  await page.keyboard.press("Control+n");
  await page.getByRole("heading", { name: "Add item" }).waitFor();
  await page.getByLabel("Name", { exact: true }).fill("Kaffe");
  await page.getByLabel("Price", { exact: true }).fill("64");
  await page.getByLabel("How many you have").fill("6");
  await page.getByRole("button", { name: "Save and add another" }).click();
  await row("Kaffe").waitFor();
  await until("empty form", async () => (await page.getByLabel("Name", { exact: true }).inputValue()) === "");
  await page.keyboard.press("Escape");
  await until("search has focus", focusIsSearch);
});

await check("add: a barcode already in stock offers to add stock", async () => {
  await page.keyboard.press("Control+n");
  await human(EAN);
  await page.keyboard.press("Enter");
  await page.getByText("You already have Havregryn").waitFor();
  await page.getByLabel("How many to add").fill("6");
  await page.getByRole("button", { name: "Add to stock" }).click();
  await until("30 in stock", async () => (await list()).items.find((i) => i.name === "Havregryn").quantity === 30);
  await page.getByText("Restocked").waitFor();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
});

await check("stock: rapid clicks and keys add up", async () => {
  const plus = row("Kaffe").getByRole("button", { name: "One more" });
  for (let i = 0; i < 8; i++) await plus.click();
  assert.equal(await count("Kaffe"), "14");
  await until("saved", async () => (await list()).items.find((i) => i.name === "Kaffe").quantity === 14);
  await searchBox().focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  for (let i = 0; i < 3; i++) await page.keyboard.press("-", { delay: 100 });
  assert.equal(await count("Kaffe"), "11");
  await until("saved", async () => (await list()).items.find((i) => i.name === "Kaffe").quantity === 11);
});

await check("stock: a typed count is sent as a count, status follows", async () => {
  await row("Kaffe").getByRole("textbox").click();
  await page.waitForTimeout(50);
  await human("3");
  await page.keyboard.press("Enter");
  await until("Low", async () => (await row("Kaffe").innerText()).includes("Low"));
  await page.locator(".tabs").getByRole("button", { name: /^Low 1/ }).click();
  await until("one row", async () => (await page.locator(".stock-row").count()) === 1);
  await page.locator(".tabs").getByRole("button", { name: /^All/ }).click();
  const kaffe = (await list({ search: "Kaffe" })).items[0];
  const history = await ipc("stock_history", { id: kaffe.id });
  assert.equal(history[0].reason, "count");
  assert.equal(history[0].delta, -8);
});

await check("stock: Enter opens, edits save, leaving unsaved asks and returns focus", async () => {
  await searchBox().focus();
  await human("kaff");
  await until("filtered", async () => (await page.locator(".stock-row").count()) === 1);
  await page.keyboard.press("Enter");
  const price = page.getByLabel("Price", { exact: true });
  await price.waitFor();
  await price.fill("1.234,5");
  await page.keyboard.press("Enter");
  await until("price saved", async () => (await list({ search: "Kaffe" })).items[0].price_minor === 123450);
  await until("price tidied", async () => (await price.inputValue()) === "1.234,50");
  await price.fill("99");
  await page.keyboard.press("Escape");
  await page.getByRole("dialog").getByText("Save changes to Kaffe?").waitFor();
  for (let i = 0; i < 5; i++) await page.keyboard.press("Tab");
  assert.ok(await page.evaluate(() => document.querySelector("dialog").contains(document.activeElement)), "focus stays in the dialog");
  await page.keyboard.press("Escape");
  await until("focus is back in the field", () => page.evaluate(() => document.activeElement.value === "99"));
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Discard" }).last().click();
  await until("pane closed", async () => (await page.locator(".pane").count()) === 0);
  await page.keyboard.press("Escape");
  assert.equal(await searchBox().inputValue(), "");
});

await check("scan: ordinary typing and Enter are untouched, scans take their digits back", async () => {
  await searchBox().focus();
  await human("hav");
  await page.waitForTimeout(200);
  await scan(EAN, "Tab");
  await page.locator(".pane .label-name", { hasText: "Havregryn" }).waitFor();
  assert.equal(await searchBox().inputValue(), "hav");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  assert.equal(await searchBox().inputValue(), "");
});

await check("sell: scan twice, search, change price, warn, issue", async () => {
  await nav("Sell");
  await scan(EAN);
  await page.locator(".sale-row").waitFor();
  await page.waitForTimeout(150);
  await scan(EAN);
  await until("two of them", async () => (await page.locator(".sale-row .stepper input").first().inputValue()) === "2");
  await human("kaff");
  await page.locator(".found [role=option]").first().waitFor();
  await page.keyboard.press("Enter");
  await until("two lines", async () => (await page.locator(".sale-row").count()) === 2);
  await page.getByLabel("Price of Kaffe").fill("50");
  await page.locator(".sale-row").nth(1).getByRole("textbox", { name: "Count" }).click();
  await page.waitForTimeout(50);
  await human("5");
  await page.keyboard.press("Enter");
  await page.getByText("Only 3 in stock").waitFor();
  assert.equal(await page.locator(".sum strong").innerText(), "287,90 kr");
  await page.getByText("Cash", { exact: true }).click();
  await page.getByRole("button", { name: "Issue receipt" }).click();
  await page.getByRole("heading", { name: /^Receipt .+ issued/ }).waitFor();
  await page.locator(".paper").waitFor();
  assert.match(await page.locator(".paper").innerText(), /287,90/);
  assert.equal((await list({ search: "Kaffe" })).items[0].quantity, -2);
});

await check("receipts: list, paper, void with a question", async () => {
  await nav("Receipts");
  await page.locator(".receipt-row").first().click();
  await page.locator(".paper").waitFor();
  await page.getByRole("button", { name: "Void", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Void receipt" }).click();
  await page.locator(".outcome", { hasText: "Receipt voided" }).waitFor();
  assert.equal((await list({ search: "Kaffe" })).items[0].quantity, 3);
  await until("list says voided", async () => (await page.locator(".receipt-row").first().innerText()).includes("Voided"));
});

await check("settings: receipt preview follows typing, a logo is shrunk, save", async () => {
  await nav("Settings");
  await page.locator(".settings nav").getByRole("button", { name: "Receipt", exact: true }).click();
  await page.getByLabel("At the bottom").fill("Tak for handlen");
  await until("preview", async () => (await page.locator(".preview .paper").innerText()).includes("Tak for handlen"));
  const png = await page.evaluate(() => {
    const c = document.createElement("canvas");
    c.width = 1600;
    c.height = 400;
    c.getContext("2d").fillRect(100, 100, 1400, 200);
    return c.toDataURL().split(",")[1];
  });
  await page.locator("input[type=file]").setInputFiles({ name: "logo.png", mimeType: "image/png", buffer: Buffer.from(png, "base64") });
  await page.locator(".preview .paper-logo").waitFor();
  assert.equal(await page.locator(".preview .paper-logo").evaluate((i) => i.decode().then(() => i.naturalWidth)), 576);
  await page.getByText("58 mm").click();
  await page.locator(".preview .paper.narrow").waitFor();
  await page.getByRole("button", { name: "Save receipt" }).click();
  await page.locator(".outcome", { hasText: "Saved" }).waitFor();
  const { settings } = await ipc("boot");
  assert.equal(settings.template.paper, "mm58");
  assert.equal(settings.template.footer, "Tak for handlen");
});

await check("settings: every section opens, theme applies at once", async () => {
  for (const s of ["Shop", "Printers", "Phone scanner", "Barcode lookup", "Server and sync", "Backup and export", "Appearance"]) {
    await page.locator(".settings nav").getByRole("button", { name: s }).click();
    await page.getByRole("heading", { level: 1, name: s }).waitFor();
  }
  await page.getByText("Dark", { exact: true }).click();
  await until("dark", () => page.evaluate(() => document.documentElement.dataset.theme === "dark"));
  await page.getByText("Light", { exact: true }).click();
  await until("light", () => page.evaluate(() => document.documentElement.dataset.theme === "light"));
  await page.getByText("Follow Windows").click();
});

await check("settings: a server that does not answer says so beside the button", async () => {
  await page.locator(".settings nav").getByRole("button", { name: "Server and sync" }).click();
  await page.getByLabel("Server address").fill(REAL ? "http://127.0.0.1:9" : "http://down");
  await page.getByRole("textbox", { name: "Access token" }).fill("x");
  await page.getByRole("button", { name: "Test connection" }).click();
  await page.locator(".test-line .outcome.bad").waitFor();
});

await check("phone: pairing opens, counts down, Esc closes, Stop ends it", async () => {
  await nav("Phone");
  await page.locator(".popover .qr svg").waitFor({ timeout: 10000 });
  await page.getByText(/^(10:00|9:5\d)$/).waitFor();
  await page.keyboard.press("Escape");
  assert.equal(await page.locator(".popover").count(), 0);
  await nav("Phone");
  await page.getByRole("button", { name: "Stop" }).click();
  await until("closed", async () => (await page.locator(".popover").count()) === 0);
});

await check("layout: nothing runs off the window, 1280 down to 640", async () => {
  for (const [w, h] of [[1280, 800], [900, 600], [640, 600]]) {
    await page.setViewportSize({ width: w, height: h });
    for (const v of ["Stock", "Sell", "Receipts", "Settings"]) {
      await nav(v);
      await page.waitForTimeout(60);
      const wide = await page.evaluate(() => {
        const out = [];
        for (const el of document.querySelectorAll("button, input, select, h1, h2")) {
          const r = el.getBoundingClientRect();
          if (r.width > 1 && (r.right > innerWidth + 1 || r.left < -1)) out.push(el.outerHTML.slice(0, 80));
        }
        return out;
      });
      assert.deepEqual(wide, [], `${v} at ${w}`);
    }
  }
  await page.setViewportSize({ width: 1280, height: 800 });
});

if (!REAL) {
  await check("fixture: a failed change puts the count back and says why", async () => {
    await nav("Stock");
    await post("/fixture/fail", { command: "stock_adjust", error: { kind: "internal", message: "The disk is full. Free some space and try again.", field: null } });
    const before = await count("Kaffe");
    await row("Kaffe").getByRole("button", { name: "One more" }).click();
    assert.equal(await count("Kaffe"), String(+before + 1));
    await row("Kaffe").getByText("The disk is full").waitFor();
    assert.equal(await count("Kaffe"), before);
  });

  await check("fixture: a late lookup never overwrites typing", async () => {
    await page.keyboard.press("Control+n");
    await human("5000112637922");
    await page.keyboard.press("Enter");
    await page.getByLabel("Name", { exact: true }).fill("Mine");
    await page.locator(".input.filled").first().waitFor();
    assert.equal(await page.getByLabel("Name", { exact: true }).inputValue(), "Mine");
    assert.equal(await page.getByLabel("Brand").inputValue(), "Coca-Cola");
    await page.keyboard.press("Escape");
    await page.getByRole("dialog").getByRole("button", { name: "Discard" }).click();
  });

  await check("fixture: Windows accent and dark mode apply live", async () => {
    await post("/fixture/emit", { type: "theme", theme: { accent: "#FFB900", dark: true } });
    await until("yellow", () => page.evaluate(() => getComputedStyle(document.querySelector(".button.primary")).backgroundColor === "rgb(255, 185, 0)"));
    await post("/fixture/emit", { type: "theme", theme: { accent: null, dark: false } });
  });

  await check("fixture: a phone scan lands in the open sale", async () => {
    await nav("Sell");
    await post("/fixture/emit", { type: "scan", scan: { code: EAN, source: "phone", device: "Pixel 8", at: Date.now() } });
    await page.locator(".sale-row", { hasText: "Havregryn" }).waitFor();
  });

  await check("fixture: joining a server that has a shop skips its questions", async () => {
    await post("/fixture/reset", { setup: false, items: 0 });
    await page.goto(BASE);
    await human("Test");
    await page.keyboard.press("Enter");
    await page.getByText("Connect to a server").click();
    await page.getByLabel("Server address").fill("http://192.168.1.20:4780");
    await page.getByRole("textbox", { name: "Access token" }).fill("wrong");
    await page.keyboard.press("Enter");
    await page.getByText("did not accept this access token").waitFor();
    await page.getByRole("textbox", { name: "Access token" }).fill("right");
    await page.keyboard.press("Enter");
    await page.getByRole("button", { name: "Join Nordhavn Kiosk" }).click();
    await page.getByRole("heading", { name: "Printer and phone" }).waitFor();
    await page.keyboard.press("Enter");
    await page.locator(".brand", { hasText: "Nordhavn Kiosk" }).waitFor();
  });

  await check("fixture: 5000 items stay smooth", async () => {
    await post("/fixture/reset", { items: 5000, delay: 15 });
    await page.goto(BASE);
    await page.locator(".stock-row").first().waitFor();
    assert.ok((await page.locator(".stock-row").count()) < 60);
    const slowest = await page.evaluate(async () => {
      const el = document.querySelector(".scroll");
      let last = performance.now();
      let worst = 0;
      for (let i = 0; i < 90; i++) {
        el.scrollTop += 900;
        await new Promise(requestAnimationFrame);
        const now = performance.now();
        worst = Math.max(worst, now - last);
        last = now;
      }
      el.scrollTop = el.scrollHeight;
      return worst;
    });
    await until("the last row is drawn", async () => (await page.locator('[aria-rowindex="5000"]').count()) === 1);
    console.log(`     slowest frame ${Math.round(slowest)} ms`);
    assert.ok(slowest < 80, `slowest frame ${slowest} ms`);
  });
}

await check("no page errors, nothing fetched from outside", () => {
  assert.deepEqual(errors, []);
  assert.deepEqual(outside, []);
});
await browser.close();
console.log(`${passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
