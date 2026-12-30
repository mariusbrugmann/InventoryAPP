import { describe, expect, it } from "vitest";
import { Agreement, newId, Outbox, type SendResult } from "../phone/reader";

const r = (code: string) => ({ code, format: "ean_13" });

describe("agreement", () => {
  it("needs two readings that match", () => {
    const a = new Agreement();
    expect(a.frame(r("1"), 0)).toBeNull();
    expect(a.frame(r("2"), 100)).toBeNull();
    expect(a.frame(r("1"), 200)).toBeNull();
    expect(a.frame(r("1"), 300)?.code).toBe("1");
  });
  const run = (frames: (t: number) => string | null, until: number, step = 100) => {
    const a = new Agreement();
    const at: number[] = [];
    for (let t = 0; t <= until; t += step) {
      const code = frames(t);
      if (a.frame(code ? r(code) : null, t)) at.push(t);
    }
    return at;
  };
  it("counts a code held still once, however long", () => {
    expect(run(() => "1", 60_000)).toEqual([100]);
  });
  it("does not take a few missed frames, or none at all for a while, for gone", () => {
    expect(run((t) => (t % 1000 < 600 ? "1" : null), 20_000)).toEqual([100]);
    const a = new Agreement();
    a.frame(r("1"), 0);
    a.frame(r("1"), 100);
    expect([a.frame(r("1"), 5000), a.frame(r("1"), 5100)]).toEqual([null, null]);
  });
  it("counts two codes side by side once each", () => {
    expect(run((t) => (Math.floor(t / 300) % 2 ? "2" : "1"), 6000)).toEqual([100, 400]);
  });
  it("sees a code leave at a slow frame rate too", () => {
    expect(run((t) => (t < 1200 || t >= 2400 ? "1" : null), 6000, 400)).toEqual([400, 2800]);
  });
  it("takes the same code again once it has left the frame", () => {
    const a = new Agreement();
    a.frame(r("1"), 0);
    a.frame(r("1"), 100);
    for (let t = 200; t <= 900; t += 100) a.frame(null, t);
    a.frame(r("1"), 1000);
    expect(a.frame(r("1"), 1100)?.code).toBe("1");
  });
});

it("makes ids the PC accepts, never twice", () => {
  const ids = Array.from({ length: 1000 }, newId);
  for (const id of ids) expect(id).toMatch(/^[A-Za-z0-9-]{8,64}$/);
  expect(new Set(ids).size).toBe(1000);
});

describe("outbox", () => {
  it("keeps order while the network is away, and stops when the session is over", async () => {
    const answers: SendResult[] = ["retry", "retry", "ok", "refused", "ended"];
    const sent: string[] = [];
    const states: Array<[number, SendResult | null]> = [];
    const box = new Outbox<string>(
      (c) => (sent.push(c), Promise.resolve(answers.shift() as SendResult)),
      (n, last) => states.push([n, last]),
      () => Promise.resolve(),
    );
    ["a", "b", "c"].forEach((c) => box.add(c));
    await new Promise((x) => setTimeout(x, 5));
    expect(sent).toEqual(["a", "a", "a", "b", "c"]);
    expect(states).toEqual([[3, "retry"], [3, "retry"], [2, "ok"], [1, "refused"], [1, "ended"]]);
    expect(box.ended).toBe(true);
  });
});
