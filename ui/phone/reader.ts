// Turns camera readings into scans: two readings must agree, and one code held in front of
// the camera counts once.

export interface Reading {
  code: string;
  format: string;
}

const REPEAT_MS = 2000;
/** Frames without the code before it counts as gone; cameras miss some. */
const GONE_FRAMES = 6;

export class Agreement {
  private candidate: string | null = null;
  private accepted: string | null = null;
  private acceptedAt = 0;
  private missed = 0;

  /** Call for every frame, with null when nothing was read. Returns a scan to send, if any. */
  frame(r: Reading | null, now: number): Reading | null {
    if (!r || r.code !== this.accepted) this.missed++;
    else this.missed = 0;
    if (this.missed >= GONE_FRAMES) this.accepted = null;
    if (!r) return null;
    if (r.code !== this.candidate) {
      this.candidate = r.code;
      return null;
    }
    if (r.code === this.accepted && now - this.acceptedAt < REPEAT_MS) return null;
    this.accepted = r.code;
    this.acceptedAt = now;
    this.missed = 0;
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
