import { useEffect, useRef, useState } from "preact/hooks";
import { ask } from "../components/Confirm";
import { Button, Outcome, useOutcome } from "../components/controls";
import { Icon } from "../components/Icon";
import { ItemFields } from "../components/ItemFields";
import { ShelfLabel } from "../components/ShelfLabel";
import { Stepper } from "../components/Stepper";
import { call, errorField, errorText, type Item, type StockMovement } from "../ipc/client";
import { formatWhen } from "../lib/dates";
import { parseCount, parseMoney } from "../lib/money";
import { currency, openSettings, store } from "../state/app";
import { draftField, draftOf, readDraft, type Draft, type DraftErrors } from "../state/draft";
import { bump, closePane, itemSaved, liveCount, loadCategories, openItem, refreshStock, setCount } from "../state/stock";
import { guardPane, leavePane } from "./leave";

/** Drafts outlive the pane, so a trip to Sell and back loses nothing. */
const drafts = new Map<string, Draft>();

export function ItemPane() {
  const item = openItem.value;
  return item ? <Editor item={item} /> : null;
}

function Editor({ item }: { item: Item }) {
  const decimals = currency.value.decimals;
  const saved = draftOf(item, decimals);
  const [draft, setDraft] = useState<Draft>(() => drafts.get(item.id) ?? saved);
  const [base, setBase] = useState(saved);
  const [errors, setErrors] = useState<DraftErrors>({});
  const { outcome, run, clear } = useOutcome();
  const dirty = JSON.stringify(draft) !== JSON.stringify(base);

  // Another register changed it: take the new values unless someone is editing.
  if (JSON.stringify(saved) !== JSON.stringify(base)) {
    setBase(saved);
    if (!dirty) setDraft(saved);
  }

  if (dirty) drafts.set(item.id, draft);
  else drafts.delete(item.id);

  const save = async (): Promise<boolean> => {
    const read = readDraft(draft, decimals);
    if ("errors" in read) {
      setErrors(read.errors);
      return false;
    }
    try {
      const next = await call("item_update", { id: item.id, draft: read.value });
      const clean = draftOf(next, decimals);
      setErrors({});
      setBase(clean);
      setDraft(clean);
      drafts.delete(item.id);
      itemSaved(next);
      void loadCategories();
      return true;
    } catch (e) {
      const f = draftField(errorField(e));
      if (f) setErrors({ [f]: errorText(e) });
      else await run(() => Promise.reject(e));
      return false;
    }
  };

  const state = useRef({ dirty, save });
  state.current = { dirty, save };
  useEffect(() => {
    guardPane(() =>
      state.current.dirty
        ? {
            title: `Save changes to ${item.name}?`,
            body: "You changed this item and have not saved it.",
            save: () => state.current.save(),
            discard: () => void drafts.delete(item.id),
          }
        : null,
    );
    return () => guardPane(null);
  }, [item.id]);

  const discard = () => {
    setDraft(base);
    setErrors({});
    clear();
  };

  const live = liveCount(item);
  const lp = store.value.label_printer;
  return (
    <div class="pane-body">
      <ShelfLabel
        name={draft.name || item.name}
        unit={draft.unit}
        price={parseMoney(draft.price, decimals)}
        currency={currency.value}
        barcode={draft.barcode.trim() || null}
        {...(lp && { ratio: lp.width_mm / lp.height_mm })}
      />
      <Button kind="quiet" class="pane-close" label="Close" onClick={() => void leavePane()}>
        <Icon name="close" />
      </Button>

      <div class="pane-scroll">
        <div class="count-line">
          <span>In stock</span>
          <Stepper value={live.value.value} of={item.name} onBump={(d) => bump(item, d)} onSet={(v) => setCount(item, v)} />
        </div>
        {live.error.value && <p class="note bad">{live.error.value}</p>}

        <PrintLabel item={item} />

        <form
          class="fields"
          onSubmit={(e) => {
            e.preventDefault();
            if (dirty) void save();
          }}
        >
          <ItemFields
            draft={draft}
            errors={errors}
            onInput={(f, v) => {
              setDraft((d) => ({ ...d, [f]: v }));
              if (errors[f]) setErrors(({ [f]: _, ...rest }) => rest);
              clear();
            }}
          />
          <div class={`save-bar ${dirty ? "" : "hidden"}`}>
            <Button onClick={discard}>Discard</Button>
            <Button kind="primary" type="submit">
              Save changes
            </Button>
          </div>
          <Outcome of={outcome} />
        </form>

        <History item={item} />

        <Button
          kind="quiet"
          class="danger-text"
          onClick={async () => {
            const a = await ask({
              title: `Archive ${item.name}?`,
              body: "It disappears from Stock and Sell. Its history and old receipts stay.",
              confirm: "Archive",
              danger: true,
            });
            if (a !== "confirm") return;
            await run(async () => {
              await call("item_archive", { id: item.id });
              drafts.delete(item.id);
              closePane();
              refreshStock();
              return null;
            });
          }}
        >
          Archive item
        </Button>
      </div>
    </div>
  );
}

function PrintLabel({ item }: { item: Item }) {
  const [copies, setCopies] = useState("1");
  const { outcome, run, fail } = useOutcome();
  if (!store.value.label_printer) {
    return (
      <div class="print-line">
        <Button onClick={() => openSettings("printers")}>Set up label printer</Button>
      </div>
    );
  }
  return (
    <>
      <div class="print-line">
        <Button
          busyLabel="Printing"
          onClick={() => {
            const n = parseCount(copies);
            if (n === null || n < 1 || n > 100) return fail("Type how many labels, from 1 to 100");
            return run(async () => {
              await call("label_print", { item_id: item.id, copies: n });
              return n === 1 ? "Label printed" : `${n} labels printed`;
            });
          }}
        >
          Print label
        </Button>
        <label class="copies">
          <input inputMode="numeric" value={copies} onInput={(e) => setCopies(e.currentTarget.value)} />
          copies
        </label>
      </div>
      <Outcome of={outcome} />
    </>
  );
}

const REASONS: Record<StockMovement["reason"], string> = {
  initial: "First count",
  manual: "Adjusted",
  restock: "Restocked",
  count: "Counted",
  sale: "Sold",
  void: "Receipt voided",
};

function History({ item }: { item: Item }) {
  const [rows, setRows] = useState<StockMovement[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [all, setAll] = useState(false);
  useEffect(() => {
    let current = true;
    call("stock_history", { id: item.id }).then(
      (r) => current && (setRows(r), setError(null)),
      (e: unknown) => current && setError(errorText(e)),
    );
    return () => {
      current = false;
    };
  }, [item.id, item.quantity, item.updated_at]);
  const shown = all ? rows : rows?.slice(0, 6);
  return (
    <section class="history" aria-label="Stock history">
      <h3>Stock history</h3>
      {error && <p class="note bad">{error}</p>}
      {rows?.length === 0 && <p class="note">No changes yet</p>}
      <ul>
        {shown?.map((m) => (
          <li key={m.id}>
            <span class="delta">{m.delta > 0 ? `+${m.delta}` : m.delta}</span>
            <span class="why">
              {REASONS[m.reason]}
              {m.note && <small>{m.note}</small>}
            </span>
            <span class="when" title={m.device_name}>
              {formatWhen(m.at)}
            </span>
          </li>
        ))}
      </ul>
      {rows && rows.length > 6 && !all && (
        <Button kind="quiet" onClick={() => setAll(true)}>
          Show all {rows.length}
        </Button>
      )}
    </section>
  );
}
