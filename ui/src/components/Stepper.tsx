import { useState } from "preact/hooks";
import { formatCount, parseCount } from "../lib/money";
import { Icon } from "./Icon";

/** A count with - and +. Typing over the number sets it. */
export function Stepper(p: {
  value: number;
  /** What is being counted, for screen readers. */
  of: string;
  min?: number;
  onBump: (delta: number) => void;
  onSet: (value: number) => void;
}) {
  const [typed, setTyped] = useState<string | null>(null);
  const commit = () => {
    if (typed === null) return;
    const n = parseCount(typed);
    setTyped(null);
    if (n !== null && n !== p.value && (p.min === undefined || n >= p.min)) p.onSet(n);
  };
  return (
    <div class="stepper" role="group" aria-label={`Count of ${p.of}`}>
      <button type="button" aria-label="One less" disabled={p.min !== undefined && p.value <= p.min} onClick={() => p.onBump(-1)}>
        <Icon name="minus" />
      </button>
      <input
        inputMode="numeric"
        aria-label={`Count of ${p.of}`}
        value={typed ?? formatCount(p.value)}
        class={typed === null && p.value < 0 ? "bad" : ""}
        onFocus={(e) => {
          setTyped(String(p.value));
          const el = e.currentTarget;
          requestAnimationFrame(() => el.select());
        }}
        onInput={(e) => setTyped(e.currentTarget.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            e.stopPropagation();
            commit();
            e.currentTarget.select();
          } else if (e.key === "Escape") {
            e.stopPropagation();
            setTyped(null);
            const el = e.currentTarget;
            requestAnimationFrame(() => el.blur());
          }
        }}
      />
      <button type="button" aria-label="One more" onClick={() => p.onBump(1)}>
        <Icon name="plus" />
      </button>
    </div>
  );
}
