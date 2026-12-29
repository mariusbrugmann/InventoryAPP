import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { StockReason } from "../src/ipc/client";
import { CountQueue } from "../src/lib/countQueue";

function setup(start: number, reply?: (delta: number) => Promise<{ quantity: number }>) {
  let server = start;
  const send = vi.fn((delta: number, _r: StockReason) => (reply ? reply(delta) : Promise.resolve({ quantity: (server += delta) })));
  const onError = vi.fn();
  const onSaved = vi.fn();
  const q = new CountQueue(start, { send, onError, onSaved, onChange: () => {} });
  return { q, send, onError, onSaved };
}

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
    expect(send.mock.calls).toEqual([[6, "manual"]]);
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
    expect(send.mock.calls[1]).toEqual([2, "manual"]);
  });

  it("puts the count back and says so on failure", async () => {
    const { q, onError } = setup(10, () => Promise.reject(new Error("no")));
    q.bump(3);
    await vi.runAllTimersAsync();
    expect(q.value).toBe(10);
    expect(onError).toHaveBeenCalledTimes(1);
  });

  it("sends a typed count as the difference", async () => {
    const { q, send } = setup(10);
    q.bump(2);
    q.count(7);
    expect(q.value).toBe(7);
    await vi.runAllTimersAsync();
    expect(send.mock.calls).toEqual([[2, "manual"], [-5, "count"]]);
    q.count(7);
    await vi.runAllTimersAsync();
    expect(send).toHaveBeenCalledTimes(2);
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
