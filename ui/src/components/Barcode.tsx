import { bars, darkRuns, type Bars } from "../lib/barcode";

const HEIGHT = 40;

/** Bars drawn from the value, with the digits where the printed symbol has them. */
export function Barcode({ value, digits = true }: { value: string; digits?: boolean }) {
  const b = bars(value);
  if (!b) return <span class="barcode-text">{value}</span>;
  const total = b.modules.length;
  const left = b.kind === "ean13" && digits ? 9 : 0;
  const guards = guardColumns(b);
  return (
    <svg
      class={`barcode ${b.kind}`}
      viewBox={`${-left} 0 ${total + left} ${HEIGHT + (digits ? 10 : 0)}`}
      role="img"
      aria-label={`Barcode ${value}`}
      shape-rendering="crispEdges"
    >
      {darkRuns(b.modules).map((r) => (
        <rect key={r.x} x={r.x} y={0} width={r.w} height={HEIGHT + (digits && guards.has(r.x) ? 5 : 0)} />
      ))}
      {digits && <Digits b={b} value={value} />}
    </svg>
  );
}

/** The long bars at the ends and middle of an EAN symbol. */
function guardColumns(b: Bars): Set<number> {
  if (b.kind === "code128") return new Set();
  const n = b.modules.length;
  const mid = (n - 5) / 2;
  return new Set([0, 2, mid + 1, mid + 3, n - 3, n - 1]);
}

function Digits({ b, value }: { b: Bars; value: string }) {
  const y = HEIGHT + 9;
  const group = (text: string, x: number, width: number) => (
    <text x={x + width / 2} y={y} text-anchor="middle" textLength={width - 6} lengthAdjust="spacing">
      {text}
    </text>
  );
  if (b.kind === "ean13") {
    const v = value.padStart(13, "0");
    return (
      <>
        <text x={-8} y={y}>
          {v[0]}
        </text>
        {group(v.slice(1, 7), 3, 42)}
        {group(v.slice(7), 50, 42)}
      </>
    );
  }
  if (b.kind === "ean8") {
    return (
      <>
        {group(value.slice(0, 4), 3, 28)}
        {group(value.slice(4), 36, 28)}
      </>
    );
  }
  return (
    <text x={b.modules.length / 2} y={y} text-anchor="middle">
      {value}
    </text>
  );
}
