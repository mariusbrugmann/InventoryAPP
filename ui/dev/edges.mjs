// The edges a first walk misses: failed saves, lost edits, lost focus, long names, big prices.
// Every check starts from a fresh page. Runs like smoke.mjs; with BASE it needs its own empty data folder.
import assert from "node:assert/strict";
import { BASE, REAL, check, done, focusIsSearch, human, ipc, list, nav, page, post, row, searchBox, until } from "./browser.mjs";

if (!REAL) await post("/fixture/reset", { items: 0 });
else
  await ipc("setup_complete", {
    store_name: "Hjørnet",
    currency: { code: "DKK", symbol: "kr", decimals: 2, position: "after" },
    default_low_stock_threshold: 5,
    default_tax_rate_bp: 2500,
    server: null,
    receipt_printer: null,
  });
const make = async (name, price_minor, quantity, over = {}) => {
  const item = await ipc("item_create", {
    draft: { name, sku: "", barcode: null, brand: "", category: "", unit: "", price_minor, tax_rate_bp: null, low_stock_threshold: null, ...over },
    initial_quantity: quantity,
  });
  assert.ok(item.id, JSON.stringify(item));
  return item;
};
const LONG = "Økologisk kaffe hele bønner fra Guatemala mørkristet uden tilsætning, pose ";
await make("Kaffe", 4950, 9, { barcode: "5701234567899" });
await make("Mælk", 1650, 9);
const rare = await make("Zz sjælden", 1000, 10, { barcode: "5709999999992" });
await make(`${LONG}1000 g`, 123456789, 3);
await make("Økologiske hele kaffebønner fra Guatemala mørkristet uden smagsstoffer", 4950, 9);
await make(`${LONG}2000 g`, 123456789, 3);
for (let i = 0; i < 60; i++) await make(`Vare ${String(i).padStart(2, "0")}`, 1000 + i, 20);

const fresh = async (w = 1280, h = 800) => {
  await page.setViewportSize({ width: w, height: h });
  await page.goto(BASE);
  await page.locator(".stock-row").first().waitFor();
};
/** The label of the field with the keyboard, or its text. */
const focused = () =>
  page.evaluate(() => {
    const el = document.activeElement;
    return el?.getAttribute("aria-label") ?? el?.labels?.[0]?.textContent ?? el?.textContent?.slice(0, 40) ?? "";
  });
const focus = (what) => until(`focus on ${what}`, async () => (await focused()) === what);
/** Seen in full, not under the shelf label or the save bar. */
const inView = (locator) =>
  locator.evaluate((el) => {
    const r = el.getBoundingClientRect();
    return [r.top + 2, r.bottom - 2].every((y) => el.contains(document.elementFromPoint(r.left + 4, y)) || el === document.elementFromPoint(r.left + 4, y));
  });
const section = (t) => page.locator(".settings nav").getByRole("button", { name: t }).click();
const sell = async (...names) => {
  await nav("Sell");
  for (const n of names) {
    await page.getByRole("combobox").fill(n);
    await page.locator(".found [role=option]").first().waitFor();
    await page.keyboard.press("Enter");
  }
};

await check("H2: a save with problems goes to the first one, in view", async () => {
  await fresh(900, 600);
  await page.keyboard.press("Control+n");
  await page.getByLabel("How many you have").fill("4");
  await page.getByRole("button", { name: "Save item" }).click();
  await focus("Name");
  assert.ok(await inView(page.locator(".pane label", { hasText: /^Name$/ })), "its label is in view");
  assert.ok(await inView(page.getByText("Type a name so you can find it again")), "its message is in view");
  await page.getByLabel("Name", { exact: true }).fill("Dublet");
  await page.getByLabel("Price", { exact: true }).fill("10");
  await page.getByLabel("Barcode", { exact: true }).fill("5701234567899");
  await page.getByLabel("How many you have").fill("5");
  await page.getByRole("button", { name: "Save item" }).click();
  await focus("Barcode");
  await until("the message is in view", () => inView(page.locator(".pane .field .note.bad")));
});

await check("H2: the same when an item is edited", async () => {
  await fresh(900, 600);
  await row("Mælk").locator(".open").click();
  await page.getByLabel("Name", { exact: true }).fill("");
  await page.getByLabel("Item number").fill("X1");
  await page.getByRole("button", { name: "Save changes" }).click();
  await focus("Name");
  assert.ok(await inView(page.getByText("Type a name so you can find it again")));
});

await check("H3: edits in Settings survive sections and screens, and are marked", async () => {
  await fresh();
  await nav("Settings");
  await section("Shop");
  await page.getByLabel("Shop name").fill("Torvet");
  await section("Receipt");
  await page.getByLabel("Under the title").fill("Nørregade 41");
  await section("Printers");
  await page.locator("section", { hasText: "Label printer" }).last().getByLabel("Label width").fill("62");
  await nav("Stock");
  await nav("Settings");
  assert.equal(await page.locator("section").last().getByLabel("Label width").inputValue(), "62");
  await section("Receipt");
  assert.equal(await page.getByLabel("Under the title").inputValue(), "Nørregade 41");
  await until("the preview has it", async () => (await page.locator(".preview .paper").innerText()).includes("Nørregade 41"));
  await section("Shop");
  assert.equal(await page.getByLabel("Shop name").inputValue(), "Torvet");
  assert.equal(await page.locator(".settings nav small", { hasText: "Unsaved" }).count(), 3);
  await page.getByRole("button", { name: "Discard" }).click();
  assert.notEqual(await page.getByLabel("Shop name").inputValue(), "Torvet");
  await section("Receipt");
  await page.getByRole("button", { name: "Save receipt" }).click();
  await until("one mark left", async () => (await page.locator(".settings nav small").count()) === 1);
  assert.equal((await ipc("boot")).settings.template.header, "Nørregade 41");
});

await check("H4: arrow, Enter, type, Enter fixes a count; Tab passes the list", async () => {
  await fresh();
  await searchBox().focus();
  await human("Vare 01");
  await until("filtered", async () => (await page.locator(".stock-row").count()) < 10);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await focus("Count of Vare 01");
  assert.ok(await page.evaluate(() => document.querySelector(".pane").contains(document.activeElement)));
  await human("7");
  await page.keyboard.press("Enter");
  await until("7 saved", async () => (await list({ search: "Vare 01" })).items[0].quantity === 7);
  await searchBox().fill("");
  await until("the whole list", async () => (await page.locator(".stock-row").count()) > 10);
  let tabs = 0;
  while (tabs < 20 && !(await page.evaluate(() => document.querySelector(".pane").contains(document.activeElement)))) {
    await page.keyboard.press("Tab", { delay: 30 });
    tabs++;
  }
  assert.ok(tabs < 12, `${tabs} Tabs to the pane`);
});

await check("H4: Esc takes back a typed count, then closes the pane", async () => {
  await fresh();
  await row("Kaffe").waitFor();
  await searchBox().fill("Kaffe");
  await until("filtered", async () => (await page.locator(".stock-row").count()) < 5);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await focus("Count of Kaffe");
  await human("77");
  await page.keyboard.press("Escape");
  assert.equal(await page.evaluate(() => document.activeElement.value), "9");
  await page.keyboard.press("Escape");
  await until("closed", async () => (await page.locator(".pane").count()) === 0);
  assert.ok(await focusIsSearch());
  assert.equal((await list({ search: "Kaffe" })).items.find((i) => i.name === "Kaffe").quantity, 9);
});

await check("M1: the keyboard has a place after save, discard, close, remove, issue and void", async () => {
  await fresh();
  await page.keyboard.press("Control+n");
  await page.getByLabel("Name", { exact: true }).fill("Tepose");
  await page.getByLabel("Price", { exact: true }).fill("20");
  await page.getByRole("button", { name: "Save item" }).click();
  await focus("Count of Tepose");
  await page.getByLabel("Brand").fill("Pickwick");
  await page.getByRole("button", { name: "Save changes" }).click();
  await focus("Name");
  await page.getByLabel("Brand").fill("Andet");
  await page.locator(".save-bar").getByRole("button", { name: "Discard" }).click();
  await focus("Name");
  await page.getByLabel("Brand").fill("Andet");
  await page.locator(".pane-close").click();
  await page.getByRole("dialog").getByRole("button", { name: "Discard" }).click();
  await until("search after the X", focusIsSearch);
  await sell("Tepose", "Mælk");
  await until("two lines", async () => (await page.locator(".sale-row").count()) === 2);
  await page.getByRole("button", { name: "Remove Mælk" }).click();
  await until("search after Remove", focusIsSearch);
  await page.getByRole("button", { name: "Issue receipt" }).click();
  await page.getByText("Ready for the next sale").waitFor();
  await human("Kaf");
  assert.equal(await page.getByRole("combobox").inputValue(), "Kaf");
  await nav("Receipts");
  await page.locator(".receipt-row").first().click();
  await page.getByRole("button", { name: "Void", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Void receipt" }).click();
  await page.getByText("Receipt voided").waitFor();
  await focus("Close");
  await page.keyboard.press("Enter");
  await until("search after closing", focusIsSearch);
});

await check("M3: Ctrl+Enter in the quantity issues with the typed number", async () => {
  await fresh();
  await sell("Mælk");
  const quantity = page.locator(".sale-row .stepper input");
  await quantity.click();
  await page.waitForTimeout(60);
  await human("0");
  await page.keyboard.press("Control+Enter");
  await page.waitForTimeout(200);
  assert.equal(await page.locator(".sale-row").count(), 1, "0 is not a quantity to sell");
  await human("3");
  await page.keyboard.press("Control+Enter");
  await page.getByRole("heading", { name: /issued/ }).waitFor();
  const [r] = (await ipc("receipts_list", { search: "", limit: 1, offset: 0 })).receipts;
  assert.equal(r.lines[0].quantity, 3);
});

await check("Stepper: fast Tab does not jump back", async () => {
  await fresh();
  await sell("Mælk");
  await page.locator(".sale-row").waitFor();
  await page.locator(".sale-row .stepper button").first().evaluate((b) => (b.disabled = false));
  for (let i = 0; i < 12; i++) {
    await page.getByLabel("Price of Mælk").focus();
    await Promise.all([1, 2, 3, 4].map(() => page.keyboard.press("Tab")));
    await page.waitForTimeout(40);
    assert.equal(await focused(), "Remove Mælk");
  }
});

await check("H5, M2, M9: long names and big prices are shown whole", async () => {
  for (const [w, h] of [[900, 600], [1280, 800]]) {
    await fresh(w, h);
    const cut = await page.evaluate(() =>
      [...document.querySelectorAll(".stock-row")]
        .filter((r) => r.textContent.includes("Guatemala"))
        .flatMap((r) => {
          const price = r.querySelector(".price");
          const range = document.createRange();
          range.selectNodeContents(price);
          return range.getBoundingClientRect().right > price.getBoundingClientRect().right + 0.5 || range.getBoundingClientRect().left < price.getBoundingClientRect().left - 0.5 ? [r.id] : [];
        }),
    );
    assert.deepEqual(cut, [], `stock price at ${w}`);
    await sell("1000 g", "2000 g");
    await until("two lines", async () => (await page.locator(".sale-row").count()) === 2);
    const sale = await page.evaluate(() =>
      [...document.querySelectorAll(".sale-row")].map((r) => {
        const name = r.querySelector(".name");
        const price = r.querySelector(".price-input");
        return { name: name.scrollWidth <= name.clientWidth && name.scrollHeight <= name.clientHeight, price: price.scrollWidth <= price.clientWidth };
      }),
    );
    assert.deepEqual(sale, [{ name: true, price: true }, { name: true, price: true }], `sale at ${w}`);
  }
});

await check("M8: the paper breaks lines only where the printer does", async () => {
  await fresh();
  await sell("1000 g", "smagsstoffer");
  await until("two lines", async () => (await page.locator(".sale-row").count()) === 2);
  await page.getByRole("button", { name: "Issue receipt" }).click();
  await page.locator(".paper").waitFor();
  if (!REAL) return; // the fixture does not break lines
  await page.evaluate(() => document.fonts.ready);
  const extra = await page.evaluate(() =>
    [...document.querySelectorAll(".paper p:not(.large)")].filter((p) => p.getBoundingClientRect().height > 21).map((p) => p.textContent),
  );
  assert.deepEqual(extra, []);
});

await check("M11: Issue receipt stays put when it fails", async () => {
  await fresh();
  await sell("Mælk");
  await until("a line", async () => (await page.locator(".sale-row").count()) === 1);
  const button = page.getByRole("button", { name: "Issue receipt" });
  const before = await button.boundingBox();
  await page.route("**/ipc/sale_create", (r) => r.fulfill({ status: 400, json: { kind: "internal", message: "The disk is full. Free some space and try again.", field: null } }));
  await button.click();
  await page.getByText("The disk is full").waitFor();
  assert.deepEqual(await button.boundingBox(), before);
  await page.unroute("**/ipc/sale_create");
});

await check("Print again only after something was printed", async () => {
  await ipc("settings_update", { receipt_printer: { connection: { type: "network", host: "127.0.0.1", port: 9 }, cut: true, open_drawer: false }, auto_print: true });
  await page.route("**/ipc/receipt_print", (r) => r.fulfill({ status: 400, json: { kind: "printer", message: "No printer answered.", field: null } }));
  await fresh();
  await sell("Mælk");
  await until("a line", async () => (await page.locator(".sale-row").count()) === 1);
  await page.getByRole("button", { name: "Issue receipt" }).click();
  await page.getByText("No printer answered.").waitFor();
  const label = page.locator(".issued .actions button").nth(1).locator("span span").first();
  assert.equal(await label.innerText(), "Print");
  await page.unroute("**/ipc/receipt_print");
  await page.route("**/ipc/receipt_print", (r) => r.fulfill({ json: {} }));
  await label.click();
  await page.getByText("Receipt printed").waitFor();
  assert.equal(await label.innerText(), "Print again");
  await page.unroute("**/ipc/receipt_print");
  await ipc("settings_update", { clear_receipt_printer: true, auto_print: false });
});

await check("L4: Tab out of the phone panel closes it", async () => {
  await fresh();
  await nav("Phone");
  await page.locator(".popover .qr svg").waitFor({ timeout: 10000 });
  await page.keyboard.press("Tab");
  await focus("Stop");
  await page.keyboard.press("Tab");
  await focus("Settings");
  assert.equal(await page.locator(".popover").count(), 0);
  await ipc("phone_stop");
});

await check("H1: new decimals ask first and convert, a new name does not", async () => {
  await fresh();
  await sell("Kaffe", "Mælk");
  await until("two lines", async () => (await page.locator(".sale-row").count()) === 2);
  await page.getByLabel("Price of Mælk").fill("12,75");
  await nav("Settings");
  await section("Shop");
  await page.getByText("EUR", { exact: true }).click();
  await page.getByText("The numbers stay the same, nothing is exchanged. 49,50 kr becomes 49,50 €.").waitFor();
  await page.getByText("Other", { exact: true }).click();
  await page.getByLabel("Code").fill("ISK");
  await page.getByLabel("Symbol", { exact: true }).fill("kr");
  await page.getByLabel("Decimals").selectOption("0");
  assert.equal(await page.getByText("The numbers stay the same").count(), 0);
  await page.getByRole("button", { name: "Save", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByText("Convert every price from 2 to 0 decimals?").waitFor();
  await dialog.getByText("49,50 becomes 50.").waitFor();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await page.waitForTimeout(100);
  assert.equal((await ipc("boot")).settings.currency.decimals, 2);
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await dialog.getByRole("button", { name: "Convert prices" }).click();
  await page.locator(".outcome", { hasText: "Saved" }).waitFor();
  assert.equal((await list({ search: "Kaffe" })).items.find((i) => i.name === "Kaffe").price_minor, 50);
  await nav("Stock");
  await until("the list shows it", async () => (await row("Kaffe").innerText()).includes("kr50"));
  await nav("Sell");
  await until("an untouched price follows", async () => (await page.getByLabel("Price of Kaffe").inputValue()) === "50");
  assert.equal(await page.getByLabel("Price of Mælk").inputValue(), "", "a typed price is asked for again");
});

// ---- found in the code review ----

const stockOf = async (id) => (await ipc("item_get", { id })).quantity;
const sellElsewhere = (item, quantity) =>
  ipc("sale_create", { lines: [{ item_id: item.id, quantity, unit_price_minor: item.price_minor }], payment: "card", note: null });
/** Changes from another till reach this window only when it asks. */
const quiet = (on) => (on ? page.route("**/events", (r) => r.abort()) : page.unroute("**/events"));

await check("R1: a scan of an item outside the list shows what is in stock now, and a typed count is absolute", async () => {
  await quiet(true);
  await fresh();
  await searchBox().fill("Mælk");
  await until("filtered", async () => (await page.locator(".stock-row").count()) < 5);
  const pane = page.locator(".pane .count-line input");
  const scanIt = async () => {
    for (const c of "5709999999992") await page.keyboard.press(c);
    await page.keyboard.press("Enter");
    await page.locator(".pane .label-name", { hasText: "Zz sjælden" }).waitFor();
  };
  await scanIt();
  assert.equal(await pane.inputValue(), "10");
  await page.keyboard.press("Escape");
  await sellElsewhere(rare, 3);
  await scanIt();
  await until("7 shown", async () => (await pane.inputValue()) === "7");
  // Sold again while the pane is open: the number shown is old now, the one typed is not.
  await sellElsewhere(rare, 2);
  await pane.click();
  await page.waitForTimeout(60);
  await human("4");
  await page.keyboard.press("Enter");
  await until("4 in stock", async () => (await stockOf(rare.id)) === 4);
  // Clicks, a count, clicks: in that order.
  await page.locator(".pane .count-line").getByRole("button", { name: "One more" }).click();
  await pane.click();
  await page.waitForTimeout(60);
  await human("20");
  await page.keyboard.press("Enter");
  await page.locator(".pane .count-line").getByRole("button", { name: "One less" }).click();
  await until("19 in stock", async () => (await stockOf(rare.id)) === 19);
  // A number that was only looked at is not a count.
  await pane.click();
  await sellElsewhere(rare, 1);
  await page.keyboard.press("Tab");
  await page.waitForTimeout(500);
  assert.equal(await stockOf(rare.id), 18);
  await quiet(false);
});

await check("R1: a scan with the keyboard in the count field changes no count", async () => {
  await fresh();
  const [milk] = (await list({ search: "Mælk" })).items;
  await searchBox().fill("Mælk");
  await until("filtered", async () => (await page.locator(".stock-row").count()) < 5);
  await page.locator(".open").first().click();
  await page.locator(".pane .count-line input").click();
  await page.waitForTimeout(60);
  await sellElsewhere(milk, 1);
  const before = await stockOf(milk.id);
  for (const c of "5709999999992") await page.keyboard.press(c);
  await page.keyboard.press("Enter");
  await page.locator(".pane .label-name", { hasText: "Zz sjælden" }).waitFor();
  await page.waitForTimeout(500);
  assert.equal(await stockOf(milk.id), before);
});

await check("R8: a scan while the receipt is being issued goes to the next sale", async () => {
  await fresh();
  await sell("Mælk");
  await page.locator(".sale-row").waitFor();
  let release;
  const gate = new Promise((r) => (release = r));
  await page.route("**/ipc/sale_create", async (r) => (await gate, r.continue()));
  await page.getByRole("button", { name: "Issue receipt" }).click();
  const code = "5709999999992";
  for (const c of code) await page.keyboard.press(c);
  await page.keyboard.press("Enter");
  await page.waitForTimeout(400);
  release();
  await page.getByRole("heading", { name: /issued/ }).waitFor();
  await page.locator(".sale-row", { hasText: "Zz sjælden" }).waitFor();
  assert.equal(await page.locator(".sale-row").count(), 1);
  await page.locator(".notice", { hasText: "Zz sjælden was scanned while the receipt was being issued, and is on the next sale." }).waitFor();
  const [r] = (await ipc("receipts_list", { search: "", limit: 1, offset: 0 })).receipts;
  assert.deepEqual(r.lines.map((l) => l.name), ["Mælk"]);
  await page.unroute("**/ipc/sale_create");
  // When issuing fails, everything is still on the sale.
  await page.getByRole("button", { name: "Next sale" }).click();
  let refuse;
  const second = new Promise((r) => (refuse = r));
  await page.route("**/ipc/sale_create", async (r) => (await second, r.fulfill({ status: 400, json: { kind: "internal", message: "The disk is full.", field: null } })));
  await page.getByRole("button", { name: "Issue receipt" }).click();
  for (const c of code) await page.keyboard.press(c);
  await page.keyboard.press("Enter");
  await page.waitForTimeout(400);
  refuse();
  await page.getByText("The disk is full.").waitFor();
  assert.equal(await page.locator(".sale-row .stepper input").inputValue(), "2");
  await page.unroute("**/ipc/sale_create");
});

await check("R15: only the first print of a sale is a new sale", async () => {
  const prints = [];
  let answer = { status: 400, json: { kind: "printer", message: "No printer answered.", field: null } };
  await page.route("**/ipc/receipt_print", (r) => (prints.push(r.request().postDataJSON().new_sale), r.fulfill(answer)));
  await ipc("settings_update", { receipt_printer: { connection: { type: "network", host: "127.0.0.1", port: 9 }, cut: true, open_drawer: true }, auto_print: true });
  await fresh();
  await sell("Mælk");
  await page.locator(".sale-row").waitFor();
  await page.getByRole("button", { name: "Issue receipt" }).click();
  await page.getByText("No printer answered.").waitFor();
  answer = { json: {} };
  const button = page.locator(".issued .actions button").nth(1);
  await button.click();
  await page.getByText("Receipt printed").waitFor();
  await button.click();
  await until("three prints", () => prints.length === 3);
  // Coming back to Sell prints nothing by itself.
  await nav("Receipts");
  await page.locator(".receipt-row").first().click();
  await page.locator(".pane").getByRole("button", { name: "Print" }).click();
  await until("four prints", () => prints.length === 4);
  await nav("Sell");
  await page.getByRole("heading", { name: /issued/ }).waitFor();
  await page.waitForTimeout(200);
  assert.deepEqual(prints, [true, true, false, false]);
  await page.unroute("**/ipc/receipt_print");
  await ipc("settings_update", { clear_receipt_printer: true, auto_print: false });
});

await done();
