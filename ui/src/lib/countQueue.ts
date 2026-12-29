// One item's stock count while someone is clicking. Shows the new count at once, sends clicks
// together, and puts the count back when a change could not be saved.
import type { StockReason } from "../ipc/client";

export interface Saved {
  quantity: number;
}

interface Change {
  delta: number;
  reason: StockReason;
}

export interface CountQueueOptions<T extends Saved> {
  send: (delta: number, reason: StockReason) => Promise<T>;
  onChange: () => void;
  onSaved: (saved: T) => void;
  onError: (error: unknown) => void;
  waitMs?: number;
}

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
    return this.waiting.reduce((sum, c) => sum + c.delta, this.confirmed + (this.inFlight?.delta ?? 0));
  }

  get busy(): boolean {
    return this.inFlight !== null || this.waiting.length > 0;
  }

  bump(delta: number, reason: StockReason = "manual"): void {
    const last = this.waiting.at(-1);
    if (last?.reason === reason) last.delta += delta;
    else this.waiting.push({ delta, reason });
    this.waiting = this.waiting.filter((c) => c.delta !== 0);
    this.opts.onChange();
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.flush(), this.opts.waitMs ?? 300);
  }

  /** Someone counted the shelf and typed what is there. */
  count(quantity: number): void {
    const delta = quantity - this.value;
    if (delta === 0) return;
    this.bump(delta, "count");
    void this.flush();
  }

  /** A fresh value from a list or another register. Ignored while our own change is on its way. */
  observe(quantity: number): void {
    if (this.inFlight || quantity === this.confirmed) return;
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
      const saved = await this.opts.send(next.delta, next.reason);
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
