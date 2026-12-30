import { useLayoutEffect, useRef } from "preact/hooks";
import type { LayoutBlock, ReceiptLayout } from "../ipc/client";
import { Barcode } from "./Barcode";

/** Text is never drawn smaller than this share of its size; it wraps instead. */
const SMALLEST = 0.8;

/** Lines arrive broken where the printer breaks them, so a wide one shrinks the print a little and does not break again. */
function fit(paper: HTMLElement): void {
  paper.classList.remove("wraps");
  paper.style.setProperty("--fit", "1");
  const lines = [...paper.querySelectorAll<HTMLElement>("p")];
  const share = Math.min(1, ...lines.map((p) => p.clientWidth / Math.max(1, p.scrollWidth)));
  if (share < SMALLEST) paper.classList.add("wraps");
  else if (share < 1) paper.style.setProperty("--fit", String(Math.floor(share * 0.985 * 1000) / 1000));
}

/** Draws exactly the blocks the printer gets. */
export function ReceiptPaper({ layout, label }: { layout: ReceiptLayout; label?: string }) {
  const paper = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = paper.current;
    if (!el) return;
    let width = -1;
    const o = new ResizeObserver(() => {
      if (el.clientWidth !== width) fit(el);
      width = el.clientWidth;
    });
    o.observe(el);
    void document.fonts.ready.then(() => fit(el));
    fit(el);
    return () => o.disconnect();
  }, [layout]);
  return (
    <div class="paper-edge">
      <div
        ref={paper} class={`paper ${layout.columns <= 32 ? "narrow" : ""}`} role="img" aria-label={label ?? summary(layout)}>
        {layout.blocks.map((b, i) => (
          <Block key={i} b={b} />
        ))}
      </div>
    </div>
  );
}

function Block({ b }: { b: LayoutBlock }) {
  switch (b.type) {
    case "logo":
      return <img key={b.data_url} class="paper-logo" src={b.data_url} alt="" onError={(e) => (e.currentTarget.hidden = true)} />;
    case "text":
      return (
        <p class={style(b)} style={{ textAlign: b.align }}>
          {b.text || "\u00a0"}
        </p>
      );
    case "row":
      return (
        <p class={`paper-row ${style(b)}`}>
          <span>{b.left}</span>
          <span>{b.right}</span>
        </p>
      );
    case "rule":
      return <hr />;
    case "space":
      return <div class="paper-space" />;
    case "barcode":
      return (
        <div class="paper-bars">
          <Barcode value={b.value} />
        </div>
      );
  }
}

const style = (b: { bold: boolean; large: boolean }) => `${b.bold ? "bold" : ""} ${b.large ? "large" : ""}`;

function summary(l: ReceiptLayout): string {
  const lines = l.blocks.flatMap((b) => (b.type === "text" ? [b.text] : b.type === "row" ? [`${b.left} ${b.right}`] : []));
  return `Receipt. ${lines.join(". ")}`;
}
