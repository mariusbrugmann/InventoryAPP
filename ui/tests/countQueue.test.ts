import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CountQueue, type Change } from "../src/lib/countQueue";

function setup(start: number, reply?: (c: Change) => Promise<{ quantity: number }>) {
  let server = start;
  const send = vi.fn((c: Change) =>
    reply ? reply(c) : Promise.resolve({ quantity: (server = c.kind === "count" ? c.quantity : server + c.delta) }),
  );
  const onError = vi.fn();
  const onSaved = vi.fn();
  const q = new CountQueue(start, { send, onError, onSaved, onChange: () => {} });
  return { q, send, onError, onSaved, sellElsewhere: (n: number) => void (server -= n) };
}

const clicks = (delta: number): Change => ({ kind: "bump", delta, reason: "manual" });
const counted = (quantity: number): Change => ({ kind: "count", quantity });

describe("count queue", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("sends rapid clicks as one change and shows them at once", async () => {
    const { q, send } = setup(10);
    for (let i = 0; i < 7; i++) q.bump(1);
    q.bump(-1);
    expect(q.value).toBe(16);
    expect(send).not.toHaveBeenCalled();
    await vi.runAllTimersAsync();
    expect(send.mock.calls).toEqual([[clicks(6)]]);
    expect(q.value).toBe(16);
    expect(q.busy).toBe(false);
  });

  it("sends nothing when clicks cancel out", async () => {
    const { q, send } = setup(10);
    q.bump(1);
    q.bump(-1);
    await vi.runAllTimersAsync();
    expect(send).not.toHaveBeenCalled();
  });

  it("holds clicks made while a change is on its way", async () => {
    let answer!: (v: { quantity: number }) => void;
    const { q, send } = setup(10, () => new Promise((r) => (answer = r)));
    q.bump(1);
    await vi.advanceTimersByTimeAsync(300);
    q.bump(1);
    q.bump(1);
    await vi.advanceTimersByTimeAsync(300);
    expect(send).toHaveBeenCalledTimes(1);
    expect(q.value).toBe(13);
    answer({ quantity: 9 }); // another register sold two meanwhile
    await vi.advanceTimersByTimeAsync(0);
    expect(q.value).toBe(11);
    expect(send.mock.calls[1]).toEqual([clicks(2)]);
  });

  it("puts the count back and says so on failure", async () => {
    const { q, onError } = setup(10, () => Promise.reject(new Error("no")));
    q.bump(3);
    await vi.runAllTimersAsync();
    expect(q.value).toBe(10);
    expect(onError).toHaveBeenCalledTimes(1);
  });

  it("sends a typed count as the number itself, so an old number on screen does no harm", async () => {
    const { q, send, sellElsewhere } = setup(10);
    sellElsewhere(3);
    q.count(7);
    await vi.runAllTimersAsync();
    expect(send.mock.calls).toEqual([[counted(7)]]);
    expect(q.value).toBe(7);
    q.count(7); // counted again, and it still matters if it changed elsewhere
    await vi.runAllTimersAsync();
    expect(send).toHaveBeenCalledTimes(2);
  });

  it("keeps clicks and counts in the order they were made", async () => {
    const { q, send } = setup(10);
    q.bump(2);
    q.count(5);
    q.count(7);
    q.bump(1);
    q.bump(1);
    expect(q.value).toBe(9);
    await vi.runAllTimersAsync();
    expect(send.mock.calls.flat()).toEqual([clicks(2), counted(7), clicks(2)]);
    expect(q.value).toBe(9);
  });

  it("leaves unsent clicks alone when a fresh value comes in", async () => {
    const { q } = setup(10);
    q.bump(1);
    q.observe(3);
    expect(q.value).toBe(11);
    await vi.runAllTimersAsync();
    expect(q.value).toBe(11);
  });

  it("takes fresh values but not over its own change", async () => {
    let answer!: (v: { quantity: number }) => void;
    const { q } = setup(10, () => new Promise((r) => (answer = r)));
    q.observe(20);
    expect(q.value).toBe(20);
    q.bump(1);
    await vi.advanceTimersByTimeAsync(300);
    q.observe(5);
    expect(q.value).toBe(21);
    answer({ quantity: 21 });
  });
});
