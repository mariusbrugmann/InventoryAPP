import { useRef, useState } from "preact/hooks";
import { formatCount, parseCount } from "../lib/money";
import { Icon } from "./Icon";

/** Selects now, and again once the new text is drawn and the mouse button is up, unless typing or Tab came first. */
function selectSoon(el: HTMLInputElement): void {
  let typed = false;
  const stop = () => (typed = true);
  el.select();
  el.addEventListener("keydown", stop, { once: true });
  requestAnimationFrame(() => {
    el.removeEventListener("keydown", stop);
    // select() takes focus back when it has moved on.
    if (!typed && document.activeElement === el) el.select();
  });
}

/** A count with - and +. Typing over the number sets it. */
export function Stepper(p: {
  value: number;
  /** What is being counted, for screen readers. */
  of: string;
  min?: number;
  onBump: (delta: number) => void;
  onSet: (value: number) => void;
  /** False in long lists, where Tab should pass by. */
  tabbable?: boolean;
  inputRef?: { current: HTMLInputElement | null };
}) {
  /** Typed by a person, not just shown for editing. */
  const edited = useRef(false);
  const [typed, setTyped] = useState<string | null>(null);
  const tab = p.tabbable === false ? -1 : undefined;
  /** False when what was typed is not a count to use. */
  const commit = (): boolean => {
    if (typed === null) return true;
    const mine = edited.current;
    edited.current = false;
    const n = parseCount(typed);
    setTyped(null);
    if (n === null || (p.min !== undefined && n < p.min)) return false;
    // Also when it matches: someone counted, and the number shown may be old.
    if (mine) p.onSet(n);
    return true;
  };
  return (
    <div class="stepper" role="group" aria-label={`Count of ${p.of}`}>
      <button type="button" tabIndex={tab} aria-label="One less" disabled={p.min !== undefined && p.value <= p.min} onClick={() => p.onBump(-1)}>
        <Icon name="minus" />
      </button>
      <input
        ref={p.inputRef}
        tabIndex={tab}
        inputMode="numeric"
        aria-label={`Count of ${p.of}`}
        value={typed ?? formatCount(p.value)}
        class={typed === null && p.value < 0 ? "bad" : ""}
        onFocus={(e) => {
          setTyped(String(p.value));
          selectSoon(e.currentTarget);
        }}
        onInput={(e) => {
          // A scanner's digits are taken back by script; that is not a count someone typed.
          edited.current = e.isTrusted || e.currentTarget.value !== String(p.value);
          setTyped(e.currentTarget.value);
        }}
        onBlur={() => void commit()}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            const usable = commit();
            // Ctrl+Enter goes on to the screen, which now sees the new number.
            if (!e.ctrlKey || !usable) e.stopPropagation();
            selectSoon(e.currentTarget);
          } else if (e.key === "Escape" && typed !== null && typed !== String(p.value)) {
            // The first Esc takes back what was typed; the next one means the screen.
            e.preventDefault();
            e.stopPropagation();
            edited.current = false;
            setTyped(String(p.value));
            selectSoon(e.currentTarget);
          }
        }}
      />
      <button type="button" tabIndex={tab} aria-label="One more" onClick={() => p.onBump(1)}>
        <Icon name="plus" />
      </button>
    </div>
  );
}
