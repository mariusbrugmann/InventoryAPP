import { describe, expect, it, vi } from "vitest";
import { BurstBuffer } from "../src/lib/burst";

function type(b: BurstBuffer<string>, text: string, start: number, gap: number, snap = () => "before") {
  [...text].forEach((c, i) => b.push(c, start + i * gap, snap));
  return start + text.length * gap;
}

describe("scan burst", () => {
  it("hands over a fast run with its ending key", () => {
    const b = new BurstBuffer<string>();
    const t = type(b, "5701234567899", 0, 8);
    const run = b.push("Enter", t, () => "");
    expect(run?.keys.map((k) => k.key).join("")).toBe("5701234567899Enter");
    expect(run?.before).toBe("before");
    expect(b.push("Enter", t + 5, () => "")).toBeNull();
  });
  it("leaves ordinary typing alone", () => {
    const b = new BurstBuffer<string>();
    const t = type(b, "havregryn", 0, 140);
    expect(b.push("Enter", t, () => "")).toBeNull();
  });
  it("ignores a fast word followed by a pause", () => {
    const b = new BurstBuffer<string>();
    const t = type(b, "kaffe", 0, 60);
    expect(b.push("Enter", t + 300, () => "")).toBeNull();
  });
  it("keeps only the scan when it follows typing, and snapshots at its first key", () => {
    const b = new BurstBuffer<string>();
    const snap = vi.fn(() => "ka");
    const t = type(b, "ka", 0, 150, () => "");
    const end = type(b, "96385074", t + 500, 5, snap);
    const run = b.push("Tab", end, () => "");
    expect(run?.keys).toHaveLength(9);
    expect(run?.before).toBe("ka");
    expect(snap).toHaveBeenCalledTimes(1);
  });
  it("skips Shift and drops the run on editing keys", () => {
    const b = new BurstBuffer<string>();
    b.push("Shift", 0, () => "");
    let t = type(b, "AB", 1, 5);
    b.push("Shift", t, () => "");
    t = type(b, "CD-1", t + 2, 5);
    expect(b.running(t)).toBe(true);
    expect(b.push("Enter", t, () => "")?.keys).toHaveLength(7);
    t = type(b, "1234", 1000, 5);
    b.push("Backspace", t, () => "");
    expect(b.push("Enter", t + 2, () => "")).toBeNull();
  });
});
