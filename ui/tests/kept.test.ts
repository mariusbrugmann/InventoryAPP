import { signal } from "@preact/signals";
import { describe, expect, it } from "vitest";
import { forgetEdits, keptForm } from "../src/state/kept";

describe("kept edits", () => {
  it("keeps an edit until it is forgotten", () => {
    const form = keptForm(() => ({ name: "Hjørnet", low: "5" }));
    form.set({ name: "Torvet" });
    expect(form.value).toEqual({ name: "Torvet", low: "5" });
    expect(form.dirty).toBe(true);
    form.forget();
    expect(form.value.name).toBe("Hjørnet");
    expect(form.dirty).toBe(false);
  });

  it("is clean again when typed back", () => {
    const form = keptForm(() => ({ c: { decimals: 2 } }));
    form.set({ c: { decimals: 0 } });
    form.set({ c: { decimals: 2 } });
    expect(form.dirty).toBe(false);
  });

  it("lets untouched fields follow a change from another till", () => {
    const saved = signal({ name: "A", low: "5" });
    const form = keptForm(() => saved.value);
    form.set({ name: "B" });
    saved.value = { name: "C", low: "9" };
    expect(form.value).toEqual({ name: "B", low: "9" });
    saved.value = { name: "B", low: "9" };
    expect(form.dirty).toBe(false);
  });

  it("forgets every form at once", () => {
    const form = keptForm(() => ({ a: "" }));
    form.set({ a: "x" });
    forgetEdits();
    expect(form.value.a).toBe("");
  });
});
