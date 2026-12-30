import { expect, it } from "vitest";
import { fillUntouched } from "../src/lib/fill";

it("never overwrites a field someone typed in, not even an emptied one", () => {
  const out = fillUntouched({ name: "My coffee", brand: "", unit: "" }, new Set(["name", "brand"]), { name: "Kaffe", brand: "Merrild", unit: "500 g" });
  expect(out.draft).toEqual({ name: "My coffee", brand: "", unit: "500 g" });
  expect([...out.filled]).toEqual(["unit"]);
});
