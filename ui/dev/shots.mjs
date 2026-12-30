// Takes a picture of every screen. Needs `npm run fixture` running.
//   node dev/shots.mjs <folder> [light|dark] [accent] [width] [height]
import { createRequire } from "node:module";
import { mkdirSync } from "node:fs";
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT ?? "playwright");
const [dir = "shots", mode = "light", accent = "#0078D4", w = "1280", h = "800"] = process.argv.slice(2);
mkdirSync(dir, { recursive: true });
const base = "http://127.0.0.1:4791";
const post = (p, b) => fetch(base + p, { method: "POST", body: JSON.stringify(b) });
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: +w, height: +h } });
page.setDefaultTimeout(4000);
page.on("pageerror", (e) => console.log("PAGE ERROR", e.message));
page.on("console", (m) => m.type() === "error" && console.log("console:", m.text()));
const scene = { accent, dark: mode === "dark" };
const tag = `${mode}-${accent.slice(1).toLowerCase()}-${w}`;
const shot = async (n) => {
  await page.waitForTimeout(260);
  await page.screenshot({ path: `${dir}/${n}-${tag}.png` });
};
const open = async (s) => {
  await post("/fixture/reset", { ...scene, ...s });
  await page.goto(base);
  await page.waitForSelector("main");
};
const nav = (t) => page.locator(".topbar").getByRole("button", { name: t, exact: true }).click();
const section = (t) => page.locator(".settings nav").getByRole("button", { name: t }).click();

async function run() {
  await open({ setup: false, items: 0 });
  await shot("01-setup-name");
  await page.keyboard.type("Nørregade Købmand", { delay: 90 });
  await page.keyboard.press("Enter");
  await page.getByText("Connect to a server").click();
  await page.getByLabel("Server address").fill("http://192.168.1.20:4780");
  await page.getByRole("button", { name: "Test connection" }).click();
  await shot("02-setup-server");
  await page.getByText("On this PC only").click();
  await page.keyboard.press("Enter");
  await shot("03-setup-currency");
  await page.getByRole("button", { name: "Continue" }).click();
  await shot("04-setup-low");
  await page.keyboard.press("Enter");
  await page.getByText("I have a receipt printer").click();
  await page.getByText("Use a phone as a barcode scanner").click();
  await shot("05-setup-devices");
  await page.getByRole("button", { name: "Open the shop" }).click();
  await shot("06-stock-empty");

  await open({ printer: true });
  await page.waitForSelector(".stock-row");
  await page.getByRole("combobox").first().fill("av");
  await page.getByText("Havregryn", { exact: true }).click();
  await shot("07-stock-item");
  await nav("Phone");
  await shot("08-phone");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await shot("09-stock");
  await page.keyboard.press("Control+n");
  await page.keyboard.type("5000112637922", { delay: 120 });
  await page.keyboard.press("Enter");
  await page.waitForSelector(".filled");
  await shot("10-add");
  await page.getByLabel("Close").click();
  await page.getByRole("button", { name: "Discard" }).waitFor();
  await shot("11-dialog");
  await page.getByRole("button", { name: "Discard" }).click();

  await nav("Sell");
  await shot("12-sell-empty");
  for (const q of ["Kaffe", "Rugbr", "Tænd", "Opvask"]) {
    await page.getByRole("combobox").fill(q);
    await page.waitForSelector(".found [role=option]");
    if (q === "Tænd") await shot("13-sell-search");
    await page.keyboard.press("Enter");
  }
  await shot("14-sell");
  await page.keyboard.press("Control+Enter");
  await page.waitForSelector(".paper");
  await shot("15-sell-issued");
  await nav("Receipts");
  await page.locator(".receipt-row").nth(1).click();
  await page.waitForSelector(".paper");
  await shot("16-receipts");
  await nav("Settings");
  let i = 17;
  for (const s of ["Shop", "Receipt", "Printers", "Phone scanner", "Barcode lookup", "Server and sync", "Appearance", "Backup and export"]) {
    await section(s);
    await shot(`${i++}-settings-${s.split(" ")[0].toLowerCase()}`);
  }
}
await run().catch(async (e) => {
  console.log(String(e).slice(0, 600));
  await page.screenshot({ path: `${dir}/failed.png` });
  process.exitCode = 1;
});
await browser.close();
