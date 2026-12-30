// Scans with the phone page through a pretend camera, against a running dev host.
//   BASE=http://127.0.0.1:4790 node dev/phone.mjs <work folder>
// The camera films the shelf label the app itself draws, so this also proves its bars read.
import assert from "node:assert/strict";
import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT ?? "playwright");
const BASE = process.env.BASE ?? "http://127.0.0.1:4790";
const dir = process.argv[2] ?? "/tmp/phone-check";
mkdirSync(dir, { recursive: true });
const ipc = async (name, args = {}) => (await fetch(`${BASE}/ipc/${name}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(args) })).json();
const EAN = "5701234567899";

// The app, with the item open.
const desk = await chromium.launch();
const app = await desk.newPage({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 3 });
await app.goto(BASE);
await app.getByRole("combobox").first().fill("Havregryn");
await app.locator(".stock-row .open").first().click();
await app.locator(".label .ean13").waitFor();
await app.waitForTimeout(300);
const label = (await app.locator(".rail").screenshot({ path: `${dir}/label.png` })).toString("base64");

// One second of 1280x720 video of it, as raw y4m.
const W = 1280;
const H = 720;
const grey = await app.evaluate(async ([data, W, H]) => {
  const img = new Image();
  img.src = `data:image/png;base64,${data}`;
  await img.decode();
  const c = document.createElement("canvas");
  c.width = W;
  c.height = H;
  const x = c.getContext("2d");
  x.fillStyle = "#777";
  x.fillRect(0, 0, W, H);
  x.translate(W / 2, H / 2);
  x.rotate(0.05);
  const s = 900 / img.width;
  x.drawImage(img, -450, (-img.height * s) / 2, 900, img.height * s);
  const d = x.getImageData(0, 0, W, H).data;
  let out = "";
  for (let i = 0; i < d.length; i += 4) out += String.fromCharCode(16 + Math.round((d[i] * 0.3 + d[i + 1] * 0.59 + d[i + 2] * 0.11) * 0.86));
  return btoa(out);
}, [label, W, H]);
const frame = Buffer.concat([Buffer.from("FRAME\n"), Buffer.from(grey, "base64"), Buffer.alloc((W * H) / 2, 128)]);
writeFileSync(`${dir}/camera.y4m`, Buffer.concat([Buffer.from(`YUV4MPEG2 W${W} H${H} F10:1 Ip A1:1 C420mpeg2\n`), ...Array(10).fill(frame)]));

const phoneBrowser = (...args) => chromium.launch({ args: ["--use-fake-device-for-media-stream", ...args] });
const { url } = await ipc("phone_start");
const local = new URL(url);
local.hostname = "127.0.0.1";
const sent = [];
const newPhone = async (browser, permissions, prepare = () => {}) => {
  const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 390, height: 780 }, deviceScaleFactor: 2, permissions });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => console.log("PAGE ERROR", e.message));
  page.on("console", (m) => m.type() === "error" && !/ERR_CONNECTION_REFUSED|ERR_FAILED|404/.test(m.text()) && console.log("console:", m.text()));
  prepare(page);
  await page.goto(local.href);
  return page;
};

const live = await phoneBrowser("--use-fake-ui-for-media-stream", `--use-file-for-fake-video-capture=${dir}/camera.y4m`);
const phone = await newPhone(live, ["camera"], (page) => page.on("request", (r) => r.url().endsWith("/scan") && sent.push(r.postDataJSON())));
await phone.locator("#code", { hasText: EAN }).waitFor({ timeout: 15000 });
await phone.locator("#status", { hasText: "Sent to the PC" }).waitFor();
await phone.screenshot({ path: `${dir}/phone-live.png` });
console.log("ok   live camera reads the app's own shelf label");
await app.locator(".topbar").getByRole("button", { name: "1 phone" }).waitFor();
await app.screenshot({ path: `${dir}/desk.png` });
console.log("ok   the app shows the phone and took the scan");
await phone.waitForTimeout(5000);
assert.equal(sent.length, 1, "held still, it counts once");
assert.match(sent[0].id, /^[A-Za-z0-9-]{8,64}$/);
console.log("ok   held still for five seconds it counts once");

const refused = await phoneBrowser();
const still = await newPhone(refused, []);
await still.locator('main[data-state="photo"]').waitFor();
await still.locator("#file").setInputFiles(`${dir}/label.png`);
await still.locator("#code", { hasText: EAN }).waitFor();
await still.screenshot({ path: `${dir}/phone-photo.png` });
console.log("ok   camera refused: a photo works");

// Two of the same thing, right after each other, and one answer that gets lost on the way back.
await app.locator(".topbar").getByRole("button", { name: "Sell", exact: true }).click();
await app.getByRole("main", { name: "Sell" }).waitFor();
const twice = [];
let lose = true;
await still.route("**/scan", async (r) => {
  twice.push(r.request().postDataJSON().id);
  const answer = await r.fetch();
  if (lose) return (lose = false), r.abort();
  return r.fulfill({ response: answer });
});
for (let i = 0; i < 2; i++) {
  await still.locator("#file").setInputFiles(`${dir}/label.png`);
  await still.locator("#status", { hasText: "Sent to the PC" }).waitFor();
}
await app.waitForTimeout(500);
assert.equal(twice.length, 3);
assert.equal(twice[0], twice[1], "a resend keeps its id");
assert.notEqual(twice[1], twice[2]);
assert.equal(await app.locator(".sale-row .stepper input").inputValue(), "2");
console.log("ok   two of the same count twice, a resend does not");

await ipc("phone_stop");
await phone.locator("#status", { hasText: "The PC does not answer" }).waitFor({ timeout: 20000 });
console.log("ok   the phone says when the PC is gone");
await phone.route("**/hello", (r) => r.fulfill({ status: 404, body: "{}" }));
await phone.locator('main[data-state="ended"]').waitFor({ timeout: 10000 });
console.log("ok   the phone says when the session has ended");
await phone.screenshot({ path: `${dir}/phone-ended.png` });
await Promise.all([desk.close(), live.close(), refused.close()]);
