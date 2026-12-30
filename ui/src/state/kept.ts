// Unsaved edits in Settings. They live here, so another section or screen loses nothing.
import { signal } from "@preact/signals";

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

export interface KeptForm<T> {
  /** The saved values with the edits on top. */
  readonly value: T;
  readonly dirty: boolean;
  set(change: Partial<T>): void;
  /** After saving, or to discard. */
  forget(): void;
}

const forms: Array<KeptForm<never>> = [];

/** Keeps only what differs from `saved`; the rest follows when another till changes something. */
export function keptForm<T extends object>(saved: () => T): KeptForm<T> {
  const edits = signal<Partial<T>>({});
  const real = (e: Partial<T>): Partial<T> => {
    const s = saved();
    return Object.fromEntries(Object.entries(e).filter(([k, v]) => !same(v, s[k as keyof T]))) as Partial<T>;
  };
  const form: KeptForm<T> = {
    get value() {
      return { ...saved(), ...edits.value };
    },
    get dirty() {
      return Object.keys(real(edits.value)).length > 0;
    },
    set(change) {
      edits.value = real({ ...edits.peek(), ...change });
    },
    forget() {
      edits.value = {};
    },
  };
  forms.push(form as unknown as KeptForm<never>);
  return form;
}

/** Another shop's settings took over. */
export function forgetEdits(): void {
  for (const f of forms) f.forget();
}
