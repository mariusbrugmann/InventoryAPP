import { describe, expect, it } from "vitest";
import { Agreement, Outbox, type SendResult } from "../phone/reader";

const r = (code: string) => ({ code, format: "ean_13" });

describe("agreement", () => {
  it("needs two readings that match", () => {
    const a = new Agreement();
    expect(a.frame(r("1"), 0)).toBeNull();
    expect(a.frame(r("2"), 100)).toBeNull();
    expect(a.frame(r("1"), 200)).toBeNull();
    expect(a.frame(r("1"), 300)?.code).toBe("1");
  });
  it("counts a code held still once, then again after two seconds", () => {
    const a = new Agreement();
    const at: number[] = [];
    for (let t = 0; t <= 2500; t += 100) if (a.frame(r("1"), t)) at.push(t);
    expect(at).toEqual([100, 2100]);
  });
  it("takes the same code again once it has left the frame", () => {
    const a = new Agreement();
    a.frame(r("1"), 0);
    a.frame(r("1"), 100);
    for (let t = 200; t < 800; t += 100) a.frame(null, t);
    a.frame(r("1"), 900);
    expect(a.frame(r("1"), 1000)?.code).toBe("1");
  });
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
