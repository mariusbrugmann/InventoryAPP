import { effect, signal } from "@preact/signals";
import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import { ask } from "../components/Confirm";
import { Button, Outcome, useOutcome } from "../components/controls";
import { Icon, Mark } from "../components/Icon";
import { ReceiptPaper } from "../components/ReceiptPaper";
import { VirtualRows } from "../components/VirtualRows";
import { call, errorText, type Receipt, type ReceiptLayout } from "../ipc/client";
import { formatWhen } from "../lib/dates";
import { PagedList } from "../lib/pagedList";
import { formatMoney } from "../lib/money";
import { dataVersion, openSettings, store, view } from "../state/app";
import { useScans } from "../state/scans";
import { refreshStock } from "../state/stock";
import { PAYMENTS } from "./Sell";

const search = signal("");
const asked = signal("");
const selected = signal<Receipt | null>(null);
const cursor = signal(-1);

export const receipts: PagedList<Receipt> = new PagedList<Receipt>(async (offset, limit) => {
  const page = await call("receipts_list", { search: asked.peek(), limit, offset });
  return { rows: page.receipts, total: page.total };
});

let started = false;
function start(): void {
  if (started) return;
  started = true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  effect(() => {
    const text = search.value.trim();
    clearTimeout(timer);
    if (text !== asked.peek()) timer = setTimeout(() => (asked.value = text), 90);
  });
  effect(() => {
    asked.value;
    cursor.value = -1;
    void receipts.reload(true);
  });
  effect(() => {
    if (dataVersion.value > 0) void receipts.reload();
  });
}

const lineSummary = (r: Receipt) => r.lines.map((l) => (l.quantity === 1 ? l.name : `${l.quantity} ${l.name}`)).join(", ");

export function Receipts() {
  const box = useRef<HTMLInputElement>(null);
  start();
  useScans((code) => (search.value = code));
  useEffect(() => {
    box.current?.focus();
    const keys = (e: KeyboardEvent) => {
      if (document.querySelector("dialog[open], .popover")) return;
      if (e.ctrlKey && e.key.toLowerCase() === "f") {
        e.preventDefault();
        return box.current?.select();
      }
      if (e.ctrlKey || e.altKey || e.metaKey) return;
      const move = { ArrowDown: 1, ArrowUp: -1, PageDown: 10, PageUp: -10 }[e.key];
      const last = (receipts.total.value ?? 0) - 1;
      if (move && last >= 0) {
        e.preventDefault();
        cursor.value = Math.max(0, Math.min(last, cursor.value + move));
        const r = receipts.at(cursor.value);
        if (r) selected.value = r;
      } else if (e.key === "Escape") {
        if (selected.value) selected.value = null;
        else search.value = "";
        box.current?.focus();
      } else if (e.key === "Enter" && document.activeElement === box.current) {
        const r = receipts.at(Math.max(0, cursor.value));
        if (r) selected.value = r;
      }
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, []);

  const r = selected.value;
  const total = receipts.total.value;
  return (
    <main class={`split ${r ? "has-pane" : ""}`} aria-label="Receipts">
      <section class="work">
        <div class="tools">
          <div class="searchbox">
            <Icon name="search" />
            <input
              ref={box}
              type="search"
              aria-label="Search by number or item"
              placeholder="Search by number or item"
              spellcheck={false}
              value={search.value}
              onInput={(e) => (search.value = e.currentTarget.value)}
            />
          </div>
        </div>
        {receipts.error.value ? (
          <div class="empty">
            <h2>The receipts could not be loaded</h2>
            <p>{errorText(receipts.error.value)}</p>
            <Button onClick={() => receipts.reload()}>Try again</Button>
          </div>
        ) : total === 0 ? (
          <div class="empty">
            <h2>{search.value.trim() ? `No receipt matches “${search.value.trim()}”` : "No receipts yet"}</h2>
            <p>{search.value.trim() ? "Try the number printed on the receipt, or an item name." : "Every sale you issue is kept here."}</p>
            {search.value.trim() ? (
              <Button onClick={() => (search.value = "")}>Show all receipts</Button>
            ) : (
              <Button kind="primary" onClick={() => (view.value = "sell")}>
                Go to Sell
              </Button>
            )}
          </div>
        ) : (
          <VirtualRows
            list={receipts}
            id="receipt-list"
            label="Receipts"
            rowHeight={52}
            cursor={cursor.value}
            row={(x, i) => (
              <div
                role="row"
                aria-selected={r?.id === x.id}
                class={`receipt-row ${r?.id === x.id ? "selected" : ""} ${x.voided_at ? "void" : ""}`}
                onClick={() => {
                  selected.value = x;
                  cursor.value = i;
                  box.current?.focus({ preventScroll: true });
                }}
              >
                <span class="gutter">{r?.id === x.id && <Mark size={14} />}</span>
                <span role="gridcell" class="number">
                  {x.number}
                  <small>{formatWhen(x.issued_at)}</small>
                </span>
                <span role="gridcell" class="what">
                  {lineSummary(x)}
                </span>
                <span role="gridcell" class="paid">
                  {x.voided_at ? "Voided" : PAYMENTS.find((p) => p.value === x.payment)?.label}
                </span>
                <span role="gridcell" class="price">
                  {formatMoney(x.total_minor, x.currency)}
                </span>
              </div>
            )}
          />
        )}
      </section>
      {r && (
        <aside class="pane" aria-label={`Receipt ${r.number}`}>
          <ReceiptPane
            key={r.id}
            receipt={r}
            onClose={() => {
              selected.value = null;
              box.current?.focus();
            }}
          />
        </aside>
      )}
    </main>
  );
}

function ReceiptPane({ receipt, onClose }: { receipt: Receipt; onClose: () => void }) {
  const [layout, setLayout] = useState<ReceiptLayout | null>(null);
  const { outcome, run } = useOutcome();
  useEffect(() => {
    call("receipt_layout", { id: receipt.id }).then(setLayout, (e: unknown) => void run(() => Promise.reject(e)));
  }, [receipt.id, receipt.voided_at]);
  // Void is gone once it has been used.
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (receipt.voided_at && document.activeElement === document.body) root.current?.querySelector<HTMLElement>(".pane-close")?.focus();
  }, [receipt.voided_at]);
  return (
    <div class="till issued" ref={root}>
      <h2>
        {receipt.number}
        <small>{receipt.voided_at ? `Voided ${formatWhen(receipt.voided_at)}` : formatWhen(receipt.issued_at)}</small>
      </h2>
      <Button kind="quiet" class="pane-close" label="Close" onClick={onClose}>
        <Icon name="close" />
      </Button>
      <div class="actions">
        {store.value.receipt_printer ? (
          <Button
            busyLabel="Printing"
            onClick={() =>
              run(async () => {
                await call("receipt_print", { id: receipt.id, new_sale: false });
                return "Receipt printed";
              })
            }
          >
            Print
          </Button>
        ) : (
          <Button onClick={() => openSettings("printers")}>Set up printer</Button>
        )}
        {!receipt.voided_at && (
          <Button
            onClick={async () => {
              const a = await ask({
                title: `Void receipt ${receipt.number}?`,
                body: "The items go back into stock. The receipt stays in the list, marked as voided. This cannot be undone.",
                confirm: "Void receipt",
                danger: true,
              });
              if (a !== "confirm") return;
              await run(async () => {
                const next = await call("receipt_void", { id: receipt.id });
                receipts.replace(next);
                selected.value = next;
                refreshStock();
                return "Receipt voided";
              });
            }}
          >
            Void
          </Button>
        )}
      </div>
      <Outcome of={outcome} />
      {receipt.note && <p class="receipt-note">Note: {receipt.note}</p>}
      <div class="paper-scroll">{layout && <ReceiptPaper layout={layout} />}</div>
    </div>
  );
}
