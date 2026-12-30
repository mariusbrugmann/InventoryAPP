// The page a phone opens after scanning the pairing code. Plain DOM, no framework.
import { prepareZXingModule, readBarcodes, type ReaderOptions } from "zxing-wasm/reader";
import wasmUrl from "zxing-wasm/reader/zxing_reader.wasm?url";
import { Agreement, newId, Outbox, type PhoneScan, type Reading, type SendResult } from "./reader";

interface Detector {
  detect(source: CanvasImageSource | ImageBitmap): Promise<Array<{ rawValue: string; format: string }>>;
}
interface DetectorClass {
  new (o: { formats: string[] }): Detector;
  getSupportedFormats(): Promise<string[]>;
}

const FORMATS = ["ean_13", "ean_8", "upc_a", "upc_e", "code_128", "code_39", "itf", "qr_code"];
const ZXING_FORMATS: NonNullable<ReaderOptions["formats"]> = ["EAN13", "EAN8", "UPCA", "UPCE", "Code128", "Code39", "ITF", "QRCode"];

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const main = $("main");
const video = $<HTMLVideoElement>("video");
const hint = $("hint");
const codeText = $("code");
const statusText = $("status");
const torch = $<HTMLButtonElement>("torch");
const retry = $<HTMLButtonElement>("retry");
const file = $<HTMLInputElement>("file");

type State = "starting" | "live" | "photo" | "ended";
const setState = (s: State) => (main.dataset["state"] = s);
const say = (text: string, tone: "" | "ok" | "warn" | "bad" = "") => {
  statusText.textContent = text;
  statusText.className = tone;
};

// ---- talking to the PC ----

const base = new URL(".", location.href);

async function post(path: string, body: unknown): Promise<SendResult> {
  const stop = new AbortController();
  const timer = setTimeout(() => stop.abort(), 6000);
  try {
    const res = await fetch(new URL(path, base), {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
      signal: stop.signal,
    });
    lastAnswer = Date.now();
    if (res.ok) return "ok";
    if (res.status === 404 || res.status === 410) return "ended";
    return res.status === 400 || res.status === 422 ? "refused" : "retry";
  } catch {
    return "retry";
  } finally {
    clearTimeout(timer);
  }
}

/** When the PC last answered. Stopping there can take its whole address away, so no 404 comes. */
let lastAnswer = Date.now();
const LOST_MS = 8000;

const outbox = new Outbox<PhoneScan>(
  (s) => post("scan", s),
  (waiting, last) => {
    if (last === "ended") return end();
    if (last === "refused") return say("The PC could not use this code. Try another barcode on the item.", "bad");
    if (last === "retry" && Date.now() - lastAnswer > LOST_MS)
      return say(GONE, "bad");
    if (last === "retry")
      return say(`No contact with the PC. ${waiting === 1 ? "This scan is" : `${waiting} scans are`} sent when it is back.`, "warn");
    say(waiting ? `Sending, ${waiting} left` : "Sent to the PC", "ok");
  },
);

function phoneName(): string {
  const ua = navigator.userAgent;
  if (/iPhone/.test(ua)) return "iPhone";
  if (/iPad/.test(ua)) return "iPad";
  // "Linux; Android 15; Pixel 8 Build/..." carries the model on some browsers.
  const model = /Android [\d.]+; ([^;)]+?)(?: Build|[;)])/.exec(ua)?.[1]?.trim();
  return model && model.length > 2 ? model : /Android/.test(ua) ? "Android phone" : "Phone";
}

const GONE = "The PC does not answer. If scanning was stopped there, make a new code under Phone and scan it.";
const CHECK_MS = 4000;
let greeting: ReturnType<typeof setTimeout> | undefined;
let lost = false;

/** Says who this is, then keeps asking whether the PC is still there. It does not keep the session alive. */
async function hello(wait = 500): Promise<void> {
  clearTimeout(greeting);
  greeting = undefined;
  const r = await post("hello", { name: phoneName() });
  if (outbox.ended) return;
  if (r === "ended") return end();
  if (r !== "retry") {
    if (lost && !outbox.waiting) say("Back in contact with the PC", "ok");
    lost = false;
  } else if (!outbox.waiting) {
    lost = true;
    if (Date.now() - lastAnswer > LOST_MS) say(GONE, "bad");
    else if (!codeText.textContent) say("No contact with the PC. Check that the phone is on the same Wi-Fi.", "warn");
  }
  if (document.hidden || greeting) return;
  greeting = setTimeout(() => void hello(Math.min(wait * 2, CHECK_MS)), r === "retry" ? wait : CHECK_MS);
}

function end(): void {
  stopCamera();
  outbox.ended = true;
  setState("ended");
  hint.textContent = "This scanning session has ended. Make a new code on the PC, under Phone, and scan it to go on.";
  codeText.textContent = "";
  say("");
}

// ---- feedback ----

let audio: AudioContext | undefined;
function unlockSound(): void {
  // Phones allow sound only after a touch.
  audio ??= new AudioContext();
  void audio.resume();
}
document.addEventListener("pointerdown", unlockSound);

function beep(): void {
  if (audio?.state !== "running") return;
  const o = audio.createOscillator();
  const g = audio.createGain();
  o.frequency.value = 1320;
  g.gain.setValueAtTime(0.15, audio.currentTime);
  g.gain.exponentialRampToValueAtTime(0.001, audio.currentTime + 0.12);
  o.connect(g).connect(audio.destination);
  o.start();
  o.stop(audio.currentTime + 0.12);
}

let hitTimer: ReturnType<typeof setTimeout> | undefined;
function accept(r: Reading): void {
  navigator.vibrate?.(60);
  beep();
  codeText.textContent = r.code;
  say("Sending");
  main.classList.add("hit");
  clearTimeout(hitTimer);
  hitTimer = setTimeout(() => main.classList.remove("hit"), 350);
  outbox.add({ id: newId(), code: r.code, format: r.format });
}

// ---- reading ----

type Read = (source: HTMLVideoElement | ImageBitmap) => Promise<Reading | null>;

async function nativeReader(): Promise<Read | null> {
  const Class = (globalThis as { BarcodeDetector?: DetectorClass }).BarcodeDetector;
  if (!Class) return null;
  try {
    const has = await Class.getSupportedFormats();
    if (!FORMATS.every((f) => has.includes(f))) return null;
    const d = new Class({ formats: FORMATS });
    return async (source) => {
      const [hit] = await d.detect(source);
      return hit?.rawValue ? { code: hit.rawValue, format: hit.format } : null;
    };
  } catch {
    return null;
  }
}

function wasmReader(): Read {
  prepareZXingModule({ overrides: { locateFile: (path: string, prefix: string) => (path.endsWith(".wasm") ? wasmUrl : prefix + path) } });
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d", { willReadFrequently: true }) as CanvasRenderingContext2D;
  return async (source) => {
    const live = source instanceof HTMLVideoElement;
    const w = live ? source.videoWidth : source.width;
    const h = live ? source.videoHeight : source.height;
    if (!w || !h) return null;
    // Live frames are read often and small; a photo gets one careful look.
    const scale = Math.min(1, (live ? 1280 : 2400) / Math.max(w, h));
    canvas.width = Math.round(w * scale);
    canvas.height = Math.round(h * scale);
    ctx.drawImage(source, 0, 0, canvas.width, canvas.height);
    const results = await readBarcodes(ctx.getImageData(0, 0, canvas.width, canvas.height), {
      formats: ZXING_FORMATS,
      tryHarder: !live,
      tryRotate: true,
      tryInvert: false,
      maxNumberOfSymbols: 1,
    });
    const hit = results.find((r) => r.isValid && r.text);
    return hit ? { code: hit.text, format: hit.format } : null;
  };
}

let reader: Promise<Read> | undefined;
const getReader = (): Promise<Read> => (reader ??= nativeReader().then((n) => n ?? wasmReader()));

// ---- camera ----

let stream: MediaStream | undefined;
let run = 0;

function stopCamera(): void {
  run++;
  stream?.getTracks().forEach((t) => t.stop());
  stream = undefined;
  torch.hidden = true;
}

async function startCamera(): Promise<void> {
  stopCamera();
  retry.hidden = true;
  if (!navigator.mediaDevices?.getUserMedia)
    return photoOnly("This browser cannot show the camera here. Take a photo of the barcode instead.", false);
  setState("starting");
  hint.textContent = "Allow the camera when the phone asks";
  const mine = run;
  try {
    const s = await navigator.mediaDevices.getUserMedia({
      audio: false,
      video: { facingMode: { ideal: "environment" }, width: { ideal: 1920 }, height: { ideal: 1080 } },
    });
    if (mine !== run || outbox.ended) return s.getTracks().forEach((t) => t.stop());
    stream = s;
    video.srcObject = s;
    await video.play();
  } catch (e) {
    if (mine !== run) return;
    const refused = (e as DOMException).name === "NotAllowedError";
    return photoOnly(
      refused
        ? "The camera is not allowed for this page. Allow it in the browser’s settings, or take a photo of the barcode."
        : "The camera could not be started. Another app may be using it. You can take a photo of the barcode instead.",
      true,
    );
  }
  setState("live");
  if (!codeText.textContent) say("Hold a barcode inside the frame");
  setUpTorch();
  void loop(mine);
}

function photoOnly(why: string, canRetry: boolean): void {
  stopCamera();
  setState("photo");
  hint.textContent = why;
  retry.hidden = !canRetry;
}

function setUpTorch(): void {
  const track = stream?.getVideoTracks()[0];
  const can = track?.getCapabilities?.() as { torch?: boolean } | undefined;
  torch.hidden = !can?.torch;
  torch.setAttribute("aria-pressed", "false");
}
torch.onclick = async () => {
  const on = torch.getAttribute("aria-pressed") !== "true";
  try {
    await stream?.getVideoTracks()[0]?.applyConstraints({ advanced: [{ torch: on } as MediaTrackConstraintSet] });
    torch.setAttribute("aria-pressed", String(on));
  } catch {
    torch.hidden = true;
  }
};

async function loop(mine: number): Promise<void> {
  const agreement = new Agreement();
  let failures = 0;
  let read: Read;
  try {
    read = await getReader();
  } catch {
    return photoOnly("The barcode reader could not be loaded. Open the page again.", true);
  }
  while (mine === run) {
    const began = performance.now();
    if (video.readyState >= 2) {
      try {
        const hit = agreement.frame(await read(video), performance.now());
        failures = 0;
        if (hit && mine === run) accept(hit);
      } catch {
        // A single bad frame is normal; a reader that never works is not.
        if (++failures === 20) {
          if ((await nativeReader()) === null) return photoOnly("The barcode reader stopped working. Open the page again.", true);
          read = wasmReader();
          reader = Promise.resolve(read);
        }
      }
    }
    await new Promise((r) => setTimeout(r, Math.max(16, 80 - (performance.now() - began))));
  }
}

file.onchange = async () => {
  const photo = file.files?.[0];
  file.value = "";
  if (!photo) return;
  codeText.textContent = "";
  say("Reading the photo");
  try {
    const hit = await (await getReader())(await createImageBitmap(photo));
    if (hit) accept(hit);
    else say("No barcode found in the photo. Move closer, keep it sharp, and try again.", "bad");
  } catch {
    say("The photo could not be read. Take another one.", "bad");
  }
};

retry.onclick = () => void startCamera();
document.addEventListener("visibilitychange", () => {
  // Phones freeze the camera of a hidden page; start it afresh on return.
  if (outbox.ended) return;
  if (document.hidden) {
    if (stream) stopCamera();
  } else if (main.dataset["state"] !== "photo") void startCamera();
  if (!document.hidden) void hello();
});

void hello();
void startCamera();
