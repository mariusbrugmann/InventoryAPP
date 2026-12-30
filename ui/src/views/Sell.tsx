import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import { Button, Choice, Field, Outcome, useOutcome } from "../components/controls";
import { Icon } from "../components/Icon";
import { ReceiptPaper } from "../components/ReceiptPaper";
import { Stepper } from "../components/Stepper";
import { call, errorText, type Item, type PaymentMethod, type Receipt, type ReceiptLayout } from "../ipc/client";
import { formatCount, formatMoney, formatPlain } from "../lib/money";
import { currency, dataVersion, openSettings, say, store } from "../state/app";
import { addLine, changeLine, issued, issueSale, lastLine, lines, note, payment, priceOf, print, removeLine, total, type Line } from "../state/sale";
import { useScans } from "../state/scans";
import { findItems, getItem, itemByBarcode, refreshStock } from "../state/stock";
import { receipts } from "./Receipts";

export const PAYMENTS: Array<{ value: PaymentMethod; label: string }> = [
  { value: "card", label: "Card" },
  { value: "cash", label: "Cash" },
  { value: "mobile", label: "Mobile" },
  { value: "other", label: "Other" },
];

export function Sell() {
  const box = useRef<HTMLInputElement>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const add = (item: Item) => {
    setProblem(null);
    addLine(item, formatPlain(item.price_minor, currency.value.decimals));
    box.current?.focus();
  };
  const byCode = async (code: string) => {
    try {
      const item = await itemByBarcode(code);
      if (item) add(item);
      else setProblem(`No item has the barcode ${code}. Add it in Stock first.`);
      return item !== null;
    } catch (e) {
      setProblem(errorText(e));
      return false;
    }
  };
  useScans((code) => void byCode(code));

  useLayoutEffect(() => box.current?.focus(), []);
  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.key.toLowerCase() === "f") {
        e.preventDefault();
        box.current?.focus();
        box.current?.select();
      }
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, []);

  return (
    <main class="split has-pane sell" aria-label="Sell">
      <section class="work">
        <ItemSearch box={box} onPick={add} onCode={byCode} onType={() => setProblem(null)} />
        <p class="problem" role="alert">
          {problem}
        </p>
        {lines.value.length ? (
          <ul class="lines" aria-label="Items in this sale">
            {lines.value.map((l) => (
              <SaleRow key={l.item.id} line={l} onRemoved={() => box.current?.focus()} />
            ))}
          </ul>
        ) : (
          <div class="empty">
            <h2>{issued.value ? "Ready for the next sale" : "Scan the first item"}</h2>
            <p>{issued.value ? "Scan an item to start it." : "Or type part of its name and press Enter."}</p>
          </div>
        )}
      </section>
      <aside class="pane" aria-label="Payment">
        {issued.value ? <Issued receipt={issued.value} onNew={() => box.current?.focus()} /> : <Till onIssued={() => box.current?.focus()} />}
      </aside>
    </main>
  );
}

function ItemSearch(p: {
  box: { current: HTMLInputElement | null };
  onPick: (item: Item) => void;
  onCode: (code: string) => Promise<boolean>;
  onType: () => void;
}) {
  const [text, setText] = useState("");
  const [found, setFound] = useState<Item[] | null>(null);
  const [at, setAt] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const asked = useRef("");

  const find = (q: string) => findItems(q, 8);
  useEffect(() => {
    const q = text.trim();
    asked.current = q;
    if (!q) return setFound(null);
    const t = setTimeout(async () => {
      try {
        const items = await find(q);
        if (asked.current !== q) return;
        setFound(items);
        setAt(0);
        setError(null);
      } catch (e) {
        if (asked.current === q) setError(errorText(e));
      }
    }, 90);
    return () => clearTimeout(t);
  }, [text]);

  const pick = (item: Item) => {
    setText("");
    setFound(null);
    p.onPick(item);
  };
  const enter = async () => {
    const q = text.trim();
    if (!q) return;
    if (/^\d{8,14}$/.test(q)) {
      if (await p.onCode(q)) setText("");
      return;
    }
    try {
      // The list may still be for an earlier text.
      const chosen = found?.[at];
      const item = chosen ?? (await find(q))[0];
      if (item) pick(item);
    } catch (e) {
      setError(errorText(e));
    }
  };

  const shown = text.trim() ? found : null;
  return (
    <div class="tools">
      <div class="searchbox">
        <Icon name="search" />
        <input
          ref={p.box}
          type="search"
          role="combobox"
          list={undefined}
          aria-label="Scan or search for an item to sell"
          aria-expanded={shown !== null}
          aria-controls="sell-found"
          aria-autocomplete="list"
          aria-activedescendant={shown?.[at] ? `found-${at}` : undefined}
          placeholder="Scan or search"
          spellcheck={false}
          value={text}
          onInput={(e) => {
            setText(e.currentTarget.value);
            setFound(null);
            p.onType();
          }}
          onKeyDown={(e) => {
            const n = shown?.length ?? 0;
            if (e.key === "ArrowDown" && n) setAt((at + 1) % n);
            else if (e.key === "ArrowUp" && n) setAt((at + n - 1) % n);
            else if (e.key === "Enter") void enter();
            else if (e.key === "Escape") setText("");
            else return;
            e.preventDefault();
          }}
        />
        {(shown || error) && (
          <ul class="found" id="sell-found" role="listbox" aria-label="Matches">
            {error && <li class="bad">{error}</li>}
            {shown?.length === 0 && <li class="none">Nothing matches</li>}
            {shown?.map((item, i) => (
              <li
                key={item.id}
                id={`found-${i}`}
                role="option"
                aria-selected={i === at}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => pick(item)}
              >
                <span class="name" title={item.name}>
                  {item.name}
                  {item.unit && <small>{item.unit}</small>}
                </span>
                <span class="stock">{item.quantity > 0 ? formatCount(item.quantity) : "None"} in stock</span>
                <span class="price">{formatMoney(item.price_minor, currency.value)}</span>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

function SaleRow({ line, onRemoved }: { line: Line; onRemoved: () => void }) {
  const { item } = line;
  const price = priceOf(line);
  const short = line.quantity > item.quantity;
  const c = currency.value;
  return (
    <li class={`sale-row ${lastLine.value === item.id ? "latest" : ""}`}>
      <div class="what">
        <span class="name" title={item.name}>
          {item.name}
        </span>
        {price === null ? (
          <span class="sub bad">Type a price like {formatPlain(1895, c.decimals)}</span>
        ) : short ? (
          <span class="sub warn">
            {item.quantity > 0 ? `Only ${formatCount(item.quantity)} in stock` : "None in stock, can still be sold"}
          </span>
        ) : (
          <span class="sub">{[item.brand, item.unit].filter(Boolean).join(", ") || "\u00a0"}</span>
        )}
      </div>
      <input
        class={`price-input ${price === null ? "invalid" : ""}`}
        aria-label={`Price of ${item.name}`}
        aria-invalid={price === null}
        inputMode="decimal"
        value={line.price}
        onFocus={(e) => e.currentTarget.select()}
        onInput={(e) => changeLine(item.id, { price: e.currentTarget.value })}
        onBlur={() => price !== null && changeLine(item.id, { price: formatPlain(price, c.decimals) })}
      />
      <Stepper
        value={line.quantity}
        of={item.name}
        min={1}
        onBump={(d) => changeLine(item.id, { quantity: line.quantity + d })}
        onSet={(v) => changeLine(item.id, { quantity: v })}
      />
      <span class="price">{price === null ? "" : formatPlain(price * line.quantity, c.decimals)}</span>
      <Button kind="quiet" label={`Remove ${item.name}`} onClick={() => (removeLine(item.id), onRemoved())}>
        <Icon name="close" />
      </Button>
    </li>
  );
}

function Till({ onIssued }: { onIssued: () => void }) {
  const { outcome, run } = useOutcome();
  const issue = () =>
    run(async () => {
      const next = await issueSale((sold, text) =>
        call("sale_create", {
          lines: sold.map((l) => ({ item_id: l.item.id, quantity: l.quantity, unit_price_minor: priceOf(l) ?? l.item.price_minor })),
          payment: payment.value,
          note: text || null,
        }),
      );
      if (!next) return null;
      if (next.length) 
        say(`${next.join(", ")} ${next.length === 1 ? "was" : "were"} scanned while the receipt was being issued, and ${next.length === 1 ? "is" : "are"} on the next sale.`);
      onIssued();
      refreshStock();
      void receipts.reload(true);
      return null;
    });
  const issueRef = useRef(issue);
  issueRef.current = issue;
  const ready = lines.value.length > 0 && total.value !== null;
  const canIssue = useRef(ready);
  canIssue.current = ready;
  const busy = useRef(false);
  const guarded = async () => {
    if (busy.current || !canIssue.current) return;
    busy.current = true;
    await issueRef.current();
    busy.current = false;
  };
  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.key === "Enter") {
        e.preventDefault();
        void guarded();
      }
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, []);

  const n = lines.value.reduce((sum, l) => sum + l.quantity, 0);
  return (
    <div class="till">
      <Choice label="Payment" value={payment.value} options={PAYMENTS} onChange={(v) => (payment.value = v)} />
      <Field label="Note for yourself, not printed" value={note.value} onInput={(v) => (note.value = v)} maxLength={200} />
      <div class="sum">
        <span>{n === 0 ? "Total" : `Total for ${formatCount(n)} ${n === 1 ? "item" : "items"}`}</span>
        <strong aria-live="polite">{total.value === null ? "Check the prices" : formatMoney(total.value, currency.value)}</strong>
      </div>
      {/* Above the button, so the button stays under the pointer. */}
      <Outcome of={outcome} />
      <Button kind="primary" class="big" disabled={!ready} busyLabel="Issuing receipt" onClick={guarded} title="Ctrl+Enter">
        Issue receipt
      </Button>
    </div>
  );
}

function Issued({ receipt, onNew }: { receipt: Receipt; onNew: () => void }) {
  const [layout, setLayout] = useState<ReceiptLayout | null>(null);
  const { outcome, run } = useOutcome();
  const hasPrinter = store.value.receipt_printer !== null;
  const send = () =>
    run(async () => {
      // Only the first print belongs to the sale and may open the cash drawer.
      const new_sale = print.peek() === "none" || print.peek() === "failed";
      print.value = "sending";
      try {
        await call("receipt_print", { id: receipt.id, new_sale });
      } catch (e) {
        if (issued.peek()?.id === receipt.id) print.value = new_sale ? "failed" : "done";
        throw e;
      }
      if (issued.peek()?.id === receipt.id) print.value = "done";
      return "Receipt printed";
    });
  useEffect(() => {
    call("receipt_layout", { id: receipt.id }).then(setLayout, () => {});
    if (store.peek().auto_print && hasPrinter && print.peek() === "none") void send();
  }, [receipt.id]);
  return (
    <div class="till issued">
      <h2>
        Receipt {receipt.number} issued
        <small>{formatMoney(receipt.total_minor, receipt.currency)}</small>
      </h2>
      <div class="actions">
        <Button
          kind="primary"
          onClick={() => {
            issued.value = null;
            onNew();
          }}
        >
          {lines.value.length ? "Next sale" : "New sale"}
        </Button>
        {hasPrinter ? (
          <Button busyLabel="Printing" onClick={send}>
            {print.value === "done" ? "Print again" : "Print"}
          </Button>
        ) : (
          <Button onClick={() => openSettings("printers")}>Set up printer</Button>
        )}
      </div>
      <Outcome of={outcome} />
      <div class="paper-scroll">{layout && <ReceiptPaper layout={layout} />}</div>
    </div>
  );
}

/** Stock numbers on open lines follow other registers. */
export function refreshSaleItems(): void {
  if (dataVersion.peek() === 0) return;
  for (const l of lines.peek())
    void getItem(l.item.id).then(
      (item) => (lines.value = lines.value.map((x) => (x.item.id === item.id ? { ...x, item } : x))),
      () => {},
    );
}
