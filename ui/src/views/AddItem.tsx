import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import { Button, Field } from "../components/controls";
import { Icon } from "../components/Icon";
import { ItemFields } from "../components/ItemFields";
import { ShelfLabel } from "../components/ShelfLabel";
import { call, errorField, errorText, type Item, type LookupResult } from "../ipc/client";
import { fillUntouched } from "../lib/fill";
import { formatCount, parseCount, parseMoney } from "../lib/money";
import { currency, openSettings, say, store } from "../state/app";
import { draftField, emptyDraft, forDecimals, readDraft, type Draft, type DraftErrors, type DraftField } from "../state/draft";
import { useScans } from "../state/scans";
import { bump, itemByBarcode, liveCount, refreshStock, showAdd, showItem } from "../state/stock";
import { useFaultFocus } from "./faults";
import { guardPane, leavePane } from "./leave";

type Lookup =
  | { state: "idle" }
  | { state: "looking" }
  | { state: "exists"; item: Item }
  | { state: "done"; result: LookupResult }
  | { state: "error"; message: string };

/** Kept outside the component, so a trip to Sell and back loses nothing. */
let kept: { key: string; draft: Draft; decimals: number; touched: Set<DraftField>; quantity: string } | null = null;

export function AddItem({ barcode }: { barcode: string }) {
  const decimals = currency.value.decimals;
  const start = kept?.key === barcode ? kept : null;
  const [draft, setDraft] = useState<Draft>(start ? forDecimals(start, decimals) : { ...emptyDraft, barcode });
  const [quantity, setQuantity] = useState(start?.quantity ?? "1");
  const [filled, setFilled] = useState<ReadonlySet<DraftField>>(new Set());
  const [errors, setErrors] = useState<DraftErrors & { quantity?: string; form?: string }>({});
  const [lookup, setLookup] = useState<Lookup>({ state: "idle" });
  const [saving, setSaving] = useState(false);
  const touched = useRef(new Set<DraftField>(start?.touched));
  const asked = useRef(0);
  const askedCode = useRef("");
  const barcodeRef = useRef<HTMLInputElement>(null);
  const nameRef = useRef<HTMLInputElement>(null);
  const priceRef = useRef<HTMLInputElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const showFault = useFaultFocus(root);

  const clean = touched.current.size === 0;
  kept = clean ? null : { key: barcode, draft, decimals, touched: touched.current, quantity };

  const draftNow = useRef(draft);
  draftNow.current = draft;
  const filledNow = useRef<ReadonlySet<DraftField>>(filled);
  const markFilled = (next: ReadonlySet<DraftField>) => {
    filledNow.current = next;
    setFilled(next);
  };

  const look = async (raw: string) => {
    const code = raw.trim();
    if (!code || code === askedCode.current) return;
    askedCode.current = code;
    const ticket = ++asked.current;
    const current = () => ticket === asked.current;
    // Whatever the previous barcode filled in belongs to the previous barcode.
    const stale = filledNow.current;
    markFilled(new Set());
    if (stale.size) setDraft((d) => ({ ...d, ...Object.fromEntries([...stale].map((f) => [f, ""])) }));
    setLookup({ state: "looking" });
    try {
      const item = await itemByBarcode(code);
      if (!current()) return;
      if (item) return setLookup({ state: "exists", item });
      const result = await call("barcode_lookup", { code });
      if (!current()) return;
      setLookup({ state: "done", result });
      if (result.status === "found") {
        const { name, brand, category, unit } = result.product;
        const out = fillUntouched(draftNow.current, touched.current, { name, brand, category, unit });
        markFilled(out.filled);
        setDraft(out.draft);
        if (document.activeElement === barcodeRef.current || document.activeElement === document.body) priceRef.current?.focus();
      } else if (document.activeElement === barcodeRef.current) nameRef.current?.focus();
    } catch (e) {
      if (current()) setLookup({ state: "error", message: errorText(e) });
    }
  };

  const scanned = (code: string) => {
    touched.current.add("barcode");
    setDraft((d) => ({ ...d, barcode: code }));
    setErrors(({ barcode: _, ...rest }) => rest);
    void look(code);
  };
  useScans(scanned, 1);

  // Before the next key press, so its character lands here.
  useLayoutEffect(() => {
    barcodeRef.current?.focus();
    if (barcode) void look(barcode);
  }, []);

  const save = async (another: boolean): Promise<boolean> => {
    if (saving) return false;
    const read = readDraft(draft, decimals);
    const count = parseCount(quantity);
    const problems = {
      ...("errors" in read ? read.errors : {}),
      ...(count === null || count < 0 ? { quantity: "Type a whole number, 0 or more" } : {}),
    };
    if ("errors" in read || count === null || count < 0) {
      setErrors(problems);
      showFault();
      return false;
    }
    setSaving(true);
    try {
      const item = await call("item_create", { draft: read.value, initial_quantity: count });
      kept = null;
      touched.current.clear();
      refreshStock();
      if (another) {
        say(`${item.name} added`);
        showAdd();
      } else showItem(item, true);
      return true;
    } catch (e) {
      const f = draftField(errorField(e));
      setErrors(f ? { [f]: errorText(e) } : { form: errorText(e) });
      showFault();
      return false;
    } finally {
      setSaving(false);
    }
  };

  const forget = () => {
    kept = null;
    touched.current.clear();
  };
  const latest = useRef(save);
  latest.current = save;
  useEffect(() => {
    guardPane(() =>
      touched.current.size
        ? {
            title: "Save this item?",
            body: "You started adding an item and have not saved it.",
            save: () => latest.current(false),
            discard: forget,
          }
        : null,
    );
    return () => guardPane(null);
  }, []);

  return (
    <div class="pane-body" ref={root}>
      <ShelfLabel
        name={draft.name}
        unit={draft.unit}
        price={parseMoney(draft.price, decimals)}
        currency={currency.value}
        barcode={draft.barcode.trim() || null}
      />
      <Button
        kind="quiet"
        class="pane-close"
        label="Close"
        onClick={() => void leavePane()}
      >
        <Icon name="close" />
      </Button>
      <form
        class="pane-scroll fields"
        onSubmit={(e) => {
          e.preventDefault();
          void save(false);
        }}
      >
        <h2>Add item</h2>
        <Field
          label="Barcode"
          placeholder="Scan or type, or leave empty"
          value={draft.barcode}
          error={errors.barcode}
          inputRef={barcodeRef}
          onInput={(v) => {
            touched.current.add("barcode");
            setDraft((d) => ({ ...d, barcode: v }));
            if (errors.barcode) setErrors(({ barcode: _, ...rest }) => rest);
          }}
          onBlur={() => void look(draft.barcode)}
          onKeyDown={(e) => {
            // Enter after a typed barcode looks it up; it does not save a half-filled item.
            if (e.key === "Enter" && draft.barcode.trim() && draft.barcode.trim() !== askedCode.current) {
              e.preventDefault();
              void look(draft.barcode);
            }
          }}
        />
        <LookupNote
          lookup={lookup}
          onRetry={() => {
            askedCode.current = "";
            void look(draft.barcode);
          }}
          onDone={forget}
        />
        <ItemFields
          skipBarcode
          draft={draft}
          errors={errors}
          filled={filled}
          nameRef={nameRef}
          priceRef={priceRef}
          onInput={(f, v) => {
            touched.current.add(f);
            setDraft((d) => ({ ...d, [f]: v }));
            if (filled.has(f)) markFilled(new Set([...filled].filter((x) => x !== f)));
            if (errors[f]) setErrors(({ [f]: _, ...rest }) => rest);
          }}
        />
        <Field
          label="How many you have"
          numeric
          value={quantity}
          error={errors.quantity}
          onInput={(v) => {
            setQuantity(v);
            if (errors.quantity) setErrors(({ quantity: _, ...rest }) => rest);
          }}
        />
        {errors.form && (
          <p class="note bad" role="alert">
            {errors.form}
          </p>
        )}
        <div class="save-bar">
          <Button onClick={() => void save(true)}>Save and add another</Button>
          <Button kind="primary" type="submit" busy={saving}>
            Save item
          </Button>
        </div>
      </form>
    </div>
  );
}

function LookupNote({ lookup, onRetry, onDone }: { lookup: Lookup; onRetry: () => void; onDone: () => void }) {
  const [more, setMore] = useState("1");
  if (lookup.state === "exists") {
    const { item } = lookup;
    const n = liveCount(item).value.value;
    const extra = parseCount(more);
    return (
      <div class="lookup" role="status">
        <p>
          You already have {item.name}, {formatCount(n)} in stock.
        </p>
        <div class="actions">
          <input class="small-count" aria-label="How many to add" inputMode="numeric" value={more} onInput={(e) => setMore(e.currentTarget.value)} />
          <Button
            kind="primary"
            disabled={extra === null || extra < 1}
            onClick={() => {
              bump(item, extra ?? 0, "restock");
              onDone();
              showItem(item, true);
            }}
          >
            Add to stock
          </Button>
          <Button
            onClick={() => {
              onDone();
              showItem(item, true);
            }}
          >
            Open it
          </Button>
        </div>
      </div>
    );
  }
  let text = "";
  let action: { label: string; run: () => void } | null = null;
  if (lookup.state === "looking") text = "Looking it up. You can keep typing.";
  else if (lookup.state === "error") {
    text = lookup.message;
    action = { label: "Try again", run: onRetry };
  } else if (lookup.state === "done") {
    switch (lookup.result.status) {
      case "found":
        text = `Filled in from ${lookup.result.product.source}. Check it and add a price.`;
        break;
      case "not_found":
        text = "Not in the online lists. Type the name and price yourself.";
        break;
      case "offline":
        text = "No internet, so nothing was filled in. Type it yourself, or";
        action = { label: "Try again", run: onRetry };
        break;
      case "disabled":
        text = "Online lookup is off. Type it yourself, or";
        action = { label: "Turn it on in Settings", run: () => openSettings("lookup") };
        break;
      case "invalid":
        text = "This is not a standard shop barcode, so there is nothing to look up. You can still use it.";
    }
  } else if (!store.value.lookup_enabled) return null;
  if (!text) return null;
  return (
    <p class="lookup" role="status">
      {text}{" "}
      {action && (
        <button type="button" class="link" onClick={action.run}>
          {action.label}
        </button>
      )}
    </p>
  );
}
