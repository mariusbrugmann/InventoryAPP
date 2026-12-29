import type { LayoutBlock, ReceiptLayout } from "../ipc/client";
import { Barcode } from "./Barcode";

/** Draws exactly the blocks the printer gets. */
export function ReceiptPaper({ layout, label }: { layout: ReceiptLayout; label?: string }) {
  return (
    <div class="paper-edge">
      <div class={`paper ${layout.columns <= 32 ? "narrow" : ""}`} role="img" aria-label={label ?? summary(layout)}>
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
