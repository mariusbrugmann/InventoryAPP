// One item's stock count while someone is clicking. Shows the new count at once, sends clicks
// together, and puts the count back when a change could not be saved. Clicks travel as a
// difference and a typed count as the number itself, in the order they were made.
import type { StockReason } from "../ipc/client";

export interface Saved {
  quantity: number;
}

export type Change = { kind: "bump"; delta: number; reason: StockReason } | { kind: "count"; quantity: number };

export interface CountQueueOptions<T extends Saved> {
  send: (change: Change) => Promise<T>;
  onChange: () => void;
  onSaved: (saved: T) => void;
  onError: (error: unknown) => void;
  waitMs?: number;
}

const apply = (n: number, c: Change): number => (c.kind === "count" ? c.quantity : n + c.delta);

export class CountQueue<T extends Saved> {
  private waiting: Change[] = [];
  private inFlight: Change | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    private confirmed: number,
    private readonly opts: CountQueueOptions<T>,
  ) {}

  /** What to show. */
  get value(): number {
    return (this.inFlight ? [this.inFlight, ...this.waiting] : this.waiting).reduce(apply, this.confirmed);
  }

  get busy(): boolean {
    return this.inFlight !== null || this.waiting.length > 0;
  }

  bump(delta: number, reason: StockReason = "manual"): void {
    const last = this.waiting.at(-1);
    if (last?.kind === "bump" && last.reason === reason) last.delta += delta;
    else this.waiting.push({ kind: "bump", delta, reason });
    this.waiting = this.waiting.filter((c) => c.kind === "count" || c.delta !== 0);
    this.opts.onChange();
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.flush(), this.opts.waitMs ?? 300);
  }

  /** Someone counted the shelf and typed what is there. Sent even when it matches: the number shown may be old. */
  count(quantity: number): void {
    if (this.waiting.at(-1)?.kind === "count") this.waiting.pop();
    this.waiting.push({ kind: "count", quantity });
    this.opts.onChange();
    void this.flush();
  }

  /** A fresh value from the backend. Our own changes come first; their answer brings the count along. */
  observe(quantity: number): void {
    if (this.busy || quantity === this.confirmed) return;
    this.confirmed = quantity;
    this.opts.onChange();
  }

  async flush(): Promise<void> {
    clearTimeout(this.timer);
    if (this.inFlight) return;
    const next = this.waiting.shift();
    if (!next) return;
    this.inFlight = next;
    try {
      const saved = await this.opts.send(next);
      this.confirmed = saved.quantity;
      this.inFlight = null;
      this.opts.onChange();
      this.opts.onSaved(saved);
      await this.flush();
    } catch (e) {
      this.inFlight = null;
      this.waiting = [];
      this.opts.onChange();
      this.opts.onError(e);
    }
  }
}
