import type { ComponentChildren } from "preact";
import { useLayoutEffect, useRef, useState } from "preact/hooks";
import type { PagedList } from "../lib/pagedList";

const OVERSCAN = 6;

/** Draws only the rows on screen. Every row is `rowHeight` tall. */
export function VirtualRows<T extends { id: string }>(p: {
  list: Pick<PagedList<T>, "at" | "show" | "total" | "version" | "starts">;
  rowHeight: number;
  label: string;
  id: string;
  cursor: number;
  row: (item: T, index: number) => ComponentChildren;
  onClick?: (e: MouseEvent) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState({ from: 0, to: 20 });
  const total = p.list.total.value ?? 0;
  p.list.version.value;

  const measure = () => {
    const el = box.current;
    if (!el) return;
    const from = Math.max(0, Math.floor(el.scrollTop / p.rowHeight) - OVERSCAN);
    const to = Math.ceil((el.scrollTop + el.clientHeight) / p.rowHeight) + OVERSCAN;
    setRange((r) => (r.from === from && r.to === to ? r : { from, to }));
    p.list.show(from, Math.max(from, Math.min(to, (p.list.total.peek() ?? to) - 1)));
  };

  useLayoutEffect(() => {
    measure();
    const o = new ResizeObserver(measure);
    if (box.current) o.observe(box.current);
    return () => o.disconnect();
  }, []);
  useLayoutEffect(measure, [total]);
  const starts = p.list.starts.value;
  useLayoutEffect(() => {
    if (box.current && starts > 0) box.current.scrollTop = 0;
  }, [starts]);

  // Keep the row the keyboard is on in view.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    if (p.cursor < 0) return;
    const top = p.cursor * p.rowHeight;
    if (top < el.scrollTop) el.scrollTop = top;
    else if (top + p.rowHeight > el.scrollTop + el.clientHeight) el.scrollTop = top + p.rowHeight - el.clientHeight;
  }, [p.cursor]);

  const rows = [];
  for (let i = range.from; i < Math.min(range.to, total); i++) {
    const item = p.list.at(i);
    rows.push(
      <div key={item?.id ?? `gap-${i}`} class="virtual-row" style={{ transform: `translateY(${i * p.rowHeight}px)`, height: `${p.rowHeight}px` }} role="presentation">
        {item ? p.row(item, i) : null}
      </div>,
    );
  }
  return (
    <div class="scroll" ref={box} tabIndex={-1} onScroll={measure} onClick={p.onClick}>
      <div role="grid" id={p.id} aria-label={p.label} aria-rowcount={total} style={{ height: `${total * p.rowHeight}px` }} class="virtual">
        {rows}
      </div>
    </div>
  );
}
