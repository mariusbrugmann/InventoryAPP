// Collects keystrokes that could be a USB scanner. A scanner types a code far faster than a
// person and ends with Enter or Tab. This only decides what is worth asking about; whether it
// was a scan is the backend's answer.
import type { KeyStroke } from "../ipc/client";

/** A longer pause than this starts a new run. */
export const MAX_GAP_MS = 80;
export const MIN_KEYS = 4;

export class BurstBuffer<Snapshot> {
  private keys: KeyStroke[] = [];
  private before: Snapshot | undefined;

  /**
   * Feed every keydown. `snapshot` runs when a run starts, before its first character lands
   * in a field. Returns the finished run when an ending key closes one worth asking about.
   */
  push(key: string, at: number, snapshot: () => Snapshot): { keys: KeyStroke[]; before: Snapshot } | null {
    const last = this.keys.at(-1);
    const fast = last !== undefined && at - last.at_ms <= MAX_GAP_MS;
    if (key === "Enter" || key === "Tab") {
      const keys = this.keys;
      const before = this.before as Snapshot;
      this.reset();
      return fast && keys.length >= MIN_KEYS ? { keys: [...keys, { key, at_ms: at }], before } : null;
    }
    if (key === "Shift" || key === "CapsLock") return null;
    if ([...key].length !== 1) {
      this.reset();
      return null;
    }
    if (!fast) {
      this.reset();
      this.before = snapshot();
    }
    this.keys.push({ key, at_ms: at });
    return null;
  }

  /** True while characters are arriving faster than a person presses separate shortcuts. */
  running(at: number): boolean {
    const last = this.keys.at(-1);
    return this.keys.length > 1 && last !== undefined && at - last.at_ms <= MAX_GAP_MS;
  }

  reset(): void {
    this.keys = [];
    this.before = undefined;
  }
}
