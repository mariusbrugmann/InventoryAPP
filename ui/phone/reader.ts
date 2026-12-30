// Turns camera readings into scans: two readings must agree, and one code held in front of
// the camera counts once.

export interface Reading {
  code: string;
  format: string;
}

/** The PC counts an id once, however often it is sent. */
export interface PhoneScan extends Reading {
  id: string;
}

/** `crypto.randomUUID` is missing where the browser does not trust the page; this is not. */
export function newId(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
}

/** A code is gone once frames have come without it for this long; cameras miss some. */
const GONE_MS = 700;

export class Agreement {
  private candidate: string | null = null;
  /** Codes that have counted and may still be in front of the camera, and since when they are unseen. */
  private counted = new Map<string, number | null>();

  /** Call for every frame, with null when nothing was read. Returns a scan to send, if any. */
  frame(r: Reading | null, now: number): Reading | null {
    for (const [code, since] of this.counted) {
      if (code === r?.code) this.counted.set(code, null);
      else if (since === null) this.counted.set(code, now);
      else if (now - since >= GONE_MS) this.counted.delete(code);
    }
    if (!r) return null;
    if (this.counted.has(r.code)) {
      this.candidate = null;
      return null;
    }
    if (r.code !== this.candidate) {
      this.candidate = r.code;
      return null;
    }
    this.counted.set(r.code, null);
    this.candidate = null;
    return r;
  }
}

export type SendResult = "ok" | "refused" | "ended" | "retry";

/** Sends in order and keeps what could not be sent. */
export class Outbox<T> {
  private items: T[] = [];
  private busy = false;
  ended = false;

  constructor(
    private readonly send: (item: T) => Promise<SendResult>,
    private readonly changed: (waiting: number, last: SendResult | null) => void,
    private readonly wait: (ms: number) => Promise<void> = (ms) => new Promise((r) => setTimeout(r, ms)),
  ) {}

  get waiting(): number {
    return this.items.length;
  }

  add(item: T): void {
    if (this.ended) return;
    this.items.push(item);
    void this.run();
  }

  private async run(): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    let pause = 500;
    while (this.items.length && !this.ended) {
      const result = await this.send(this.items[0] as T);
      if (result === "ended") {
        this.ended = true;
        this.changed(this.items.length, result);
        break;
      }
      if (result === "retry") {
        this.changed(this.items.length, result);
        await this.wait(pause);
        pause = Math.min(pause * 2, 5000);
        continue;
      }
      this.items.shift();
      pause = 500;
      this.changed(this.items.length, result);
    }
    this.busy = false;
  }
}
