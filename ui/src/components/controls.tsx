import type { ComponentChildren } from "preact";
import { useId, useRef, useState } from "preact/hooks";
import { errorText } from "../ipc/client";

interface ButtonProps {
  children: ComponentChildren;
  kind?: "primary" | "plain" | "quiet" | "danger";
  onClick?: () => unknown;
  type?: "button" | "submit";
  disabled?: boolean;
  /** Shown in place of the label while `onClick` is working. The button keeps its width. */
  busyLabel?: string;
  busy?: boolean;
  label?: string;
  pressed?: boolean;
  title?: string;
  class?: string;
}

export function Button(p: ButtonProps) {
  const [working, setWorking] = useState(false);
  const busy = working || (p.busy ?? false);
  const click = async () => {
    if (busy) return;
    const out = p.onClick?.();
    if (out instanceof Promise) {
      setWorking(true);
      try {
        await out;
      } finally {
        setWorking(false);
      }
    }
  };
  return (
    <button
      type={p.type ?? "button"}
      class={`button ${p.kind ?? "plain"} ${p.class ?? ""}`}
      disabled={p.disabled}
      aria-disabled={busy}
      aria-label={p.label}
      aria-pressed={p.pressed}
      title={p.title}
      onClick={p.onClick ? () => void click() : p.busy ? (e) => e.preventDefault() : undefined}
    >
      {p.busyLabel ? (
        <span class="stack">
          <span class={busy ? "hidden" : ""}>{p.children}</span>
          <span class={busy ? "" : "hidden"}>{p.busyLabel}</span>
        </span>
      ) : (
        p.children
      )}
    </button>
  );
}

/** Runs an action and keeps its outcome as a line to show beside the control. */
export function useOutcome() {
  const [outcome, set] = useState<{ ok: boolean; text: string } | null>(null);
  const run = async (work: () => Promise<string | null>) => {
    set(null);
    try {
      const text = await work();
      if (text) set({ ok: true, text });
      return true;
    } catch (e) {
      set({ ok: false, text: errorText(e) });
      return false;
    }
  };
  return { outcome, run, clear: () => set(null), fail: (text: string) => set({ ok: false, text }) };
}

export function Outcome({ of }: { of: { ok: boolean; text: string } | null }) {
  return (
    <p class={`outcome ${of && !of.ok ? "bad" : ""}`} role="status">
      {of?.text}
    </p>
  );
}

interface FieldProps {
  label: string;
  value: string;
  onInput: (v: string) => void;
  onBlur?: () => void;
  hint?: ComponentChildren;
  error?: string | null | undefined;
  suffix?: string;
  type?: "text" | "password";
  numeric?: boolean;
  placeholder?: string;
  filled?: boolean;
  autoFocus?: boolean;
  lines?: number;
  list?: string[];
  maxLength?: number;
  inputRef?: { current: HTMLInputElement | null };
  onKeyDown?: (e: KeyboardEvent) => void;
  class?: string;
}

export function Field(p: FieldProps) {
  const id = useId();
  const own = useRef<HTMLInputElement>(null);
  const common = {
    id,
    value: p.value,
    placeholder: p.placeholder,
    autoFocus: p.autoFocus,
    maxLength: p.maxLength,
    spellcheck: false,
    "aria-invalid": p.error ? true : undefined,
    "aria-describedby": p.error || p.hint ? `${id}-note` : undefined,
  };
  return (
    <div class={`field ${p.class ?? ""}`}>
      <label for={id}>{p.label}</label>
      <div class={`input ${p.filled ? "filled" : ""} ${p.error ? "invalid" : ""} ${p.lines ? "tall" : ""}`}>
        {p.lines ? (
          <textarea {...common} rows={p.lines} onInput={(e) => p.onInput(e.currentTarget.value)} />
        ) : (
          <input
            {...common}
            ref={p.inputRef ?? own}
            type={(p.type ?? "text") as "text"}
            autocomplete="off"
            inputMode={p.numeric ? "decimal" : undefined}
            {...(p.list?.length ? { list: `${id}-list` } : {})}
            onInput={(e) => p.onInput(e.currentTarget.value)}
            onBlur={p.onBlur}
            onKeyDown={p.onKeyDown}
          />
        )}
        {p.suffix && <span class="suffix">{p.suffix}</span>}
      </div>
      {p.list?.length ? (
        <datalist id={`${id}-list`}>
          {p.list.map((o) => (
            <option key={o} value={o} />
          ))}
        </datalist>
      ) : null}
      {(p.error || p.hint) && (
        <p class={`note ${p.error ? "bad" : ""}`} id={`${id}-note`}>
          {p.error || p.hint}
        </p>
      )}
    </div>
  );
}

export function Select<T extends string>(p: {
  label: string;
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (v: T) => void;
  hideLabel?: boolean;
  hint?: string;
}) {
  const id = useId();
  return (
    <div class="field">
      <label for={id} class={p.hideLabel ? "sr" : ""}>
        {p.label}
      </label>
      <select id={id} value={p.value} onChange={(e) => p.onChange(e.currentTarget.value as T)}>
        {p.options.map((o) => (
          <option key={o.value} value={o.value} selected={o.value === p.value}>
            {o.label}
          </option>
        ))}
      </select>
      {p.hint && <p class="note">{p.hint}</p>}
    </div>
  );
}

/** One of a few, all visible. */
export function Choice<T extends string>(p: {
  label: string;
  value: T | null;
  options: Array<{ value: T; label: string; detail?: string }>;
  onChange: (v: T) => void;
  hideLabel?: boolean;
  stacked?: boolean;
}) {
  const name = useId();
  return (
    <fieldset class={`choice ${p.stacked ? "stacked" : ""}`}>
      <legend class={p.hideLabel ? "sr" : ""}>{p.label}</legend>
      <div class="options">
        {p.options.map((o) => (
          <label key={o.value}>
            <input type="radio" name={name} checked={p.value === o.value} onChange={() => p.onChange(o.value)} />
            <span>
              {o.label}
              {o.detail && <small>{o.detail}</small>}
            </span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

export function Switch(p: { label: string; hint?: string; checked: boolean; disabled?: boolean; onChange: (v: boolean) => void }) {
  const id = useId();
  return (
    <div class="switch">
      <input
        id={id}
        type="checkbox"
        role="switch"
        checked={p.checked}
        disabled={p.disabled}
        aria-describedby={p.hint ? `${id}-note` : undefined}
        onChange={(e) => p.onChange(e.currentTarget.checked)}
      />
      <label for={id}>{p.label}</label>
      {p.hint && (
        <p class="note" id={`${id}-note`}>
          {p.hint}
        </p>
      )}
    </div>
  );
}
