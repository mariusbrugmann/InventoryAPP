import type { ComponentChildren } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import { ask } from "../components/Confirm";
import { Button, Choice, Field, Outcome, Select, Switch, useOutcome } from "../components/controls";
import { CurrencyFields, currencyProblem } from "../components/CurrencyFields";
import { Pairing } from "../components/Pairing";
import { ConnectionFields, connectionDraft, readConnection } from "../components/PrinterForm";
import { ReceiptPaper } from "../components/ReceiptPaper";
import { call, errorText, type ExportKind, type LabelLanguage, type LabelPrinter, type PaperWidth, type ReceiptLayout, type ReceiptPrinter, type ReceiptTemplate, type ServerInfo, type SyncStatus } from "../ipc/client";
import { currencyHint, decimalsQuestion } from "../lib/currencyChange";
import { formatWhen } from "../lib/dates";
import { logoFromFile } from "../lib/logo";
import { formatPercent, parseCount, parsePercent } from "../lib/money";
import { boot, patchSettings, settings, settingsSection, store, sync, version, type SettingsSection } from "../state/app";
import { forgetEdits, keptForm, type KeptForm } from "../state/kept";
import { useScans } from "../state/scans";
import { refreshStock } from "../state/stock";
import { receipts } from "./Receipts";
import { TestPrint } from "./Setup";

const SECTIONS: Array<{ id: SettingsSection; label: string }> = [
  { id: "store", label: "Shop" },
  { id: "receipt", label: "Receipt" },
  { id: "printers", label: "Printers" },
  { id: "phone", label: "Phone scanner" },
  { id: "lookup", label: "Barcode lookup" },
  { id: "server", label: "Server and sync" },
  { id: "appearance", label: "Appearance" },
  { id: "backup", label: "Backup and export" },
];

const shopForm = keptForm(() => {
  const s = store.value;
  return {
    name: s.store_name,
    till: s.device_name,
    currency: s.currency,
    vat: formatPercent(s.default_tax_rate_bp),
    low: String(s.default_low_stock_threshold),
  };
});
const receiptForm = keptForm<ReceiptTemplate>(() => store.value.template);
const receiptPrinterOf = (p: ReceiptPrinter | null) => ({
  connection: connectionDraft(p?.connection),
  cut: p?.cut ?? true,
  drawer: p?.open_drawer ?? false,
});
const receiptPrinterForm = keptForm(() => receiptPrinterOf(store.value.receipt_printer));
const labelPrinterOf = (p: LabelPrinter | null) => ({
  connection: connectionDraft(p?.connection),
  language: p?.language ?? ("zpl" as LabelLanguage),
  w: String(p?.width_mm ?? 50),
  h: String(p?.height_mm ?? 30),
});
const labelPrinterForm = keptForm(() => labelPrinterOf(store.value.label_printer));
const serverForm = keptForm(() => ({ url: "", token: "" }));

const FORMS: Partial<Record<SettingsSection, Array<{ readonly dirty: boolean }>>> = {
  store: [shopForm],
  receipt: [receiptForm],
  printers: [receiptPrinterForm, labelPrinterForm],
};
const unsaved = (id: SettingsSection) => FORMS[id]?.some((f) => f.dirty) ?? false;

/** Beside Save while there is something to save. */
function Discard<T>({ form, onDone }: { form: KeptForm<T>; onDone: () => void }) {
  return form.dirty ? <Button onClick={() => (form.forget(), onDone())}>Discard</Button> : null;
}

export function Settings() {
  const open = settingsSection.value;
  useScans(() => {});
  const Section = VIEWS[open];
  return (
    <main class="settings" aria-label="Settings">
      <nav aria-label="Settings">
        {SECTIONS.map((s) => (
          <button key={s.id} type="button" aria-current={open === s.id ? "page" : undefined} onClick={() => (settingsSection.value = s.id)}>
            {s.label}
            {unsaved(s.id) && <small>Unsaved</small>}
          </button>
        ))}
        <p>Version {version.value}</p>
      </nav>
      <div class="settings-body" key={open}>
        <h1>{SECTIONS.find((s) => s.id === open)?.label}</h1>
        <Section />
      </div>
    </main>
  );
}

const VIEWS: Record<SettingsSection, () => ComponentChildren> = {
  store: Shop,
  receipt: ReceiptEditor,
  printers: Printers,
  phone: Phone,
  lookup: LookupSwitch,
  server: Server,
  appearance: Appearance,
  backup: Backup,
};

function Shop() {
  const s = store.value;
  const { name, till, currency, vat, low } = shopForm.value;
  const [round, setRound] = useState(0);
  const { outcome, run, fail, clear } = useOutcome();
  const set = (change: Partial<typeof shopForm.value>) => (shopForm.set(change), clear());
  const save = async () => {
    const tax = parsePercent(vat);
    const n = parseCount(low);
    if (!name.trim()) return fail("The shop needs a name");
    const wrong = currencyProblem(currency);
    if (wrong) return fail(wrong);
    if (tax === null) return fail("The VAT rate is a percentage from 0 to 100");
    if (n === null || n < 0) return fail("Low stock is a whole number, 0 or more");
    const question = decimalsQuestion(s.currency, currency);
    if (question && (await ask(question)) !== "confirm") return;
    return run(async () => {
      await patchSettings({
        store_name: name.trim(),
        device_name: till.trim() || s.device_name,
        currency,
        default_tax_rate_bp: tax,
        default_low_stock_threshold: n,
      });
      shopForm.forget();
      refreshStock();
      void receipts.reload();
      return "Saved";
    });
  };
  const hint = currencyHint(s.currency, currency);
  return (
    <form class="fields" onSubmit={(e) => (e.preventDefault(), void save())}>
      <Field label="Shop name" value={name} onInput={(name) => set({ name })} maxLength={60} />
      <CurrencyFields key={round} value={currency} onChange={(currency) => set({ currency })} />
      {hint && <p class="note">{hint}</p>}
      <div class="pair">
        <Field label="Usual VAT rate" numeric suffix="%" value={vat} onInput={(vat) => set({ vat })} />
        <Field label="Low stock at" numeric value={low} onInput={(low) => set({ low })} />
      </div>
      <Field
        label="Name of this till"
        value={till}
        onInput={(till) => set({ till })}
        hint={`Shown in the stock history. Receipts from this till start with ${s.register_code}.`}
      />
      <div class="test-line">
        <Button kind="primary" type="submit">
          Save
        </Button>
        <Discard form={shopForm} onDone={() => (setRound(round + 1), clear())} />
        <Outcome of={outcome} />
      </div>
    </form>
  );
}

const TOGGLES: Array<{ key: keyof ReceiptTemplate & `show_${string}`; label: string }> = [
  { key: "show_number", label: "Receipt number" },
  { key: "show_date", label: "Date and time" },
  { key: "show_unit_price", label: "Price per item" },
  { key: "show_tax", label: "VAT" },
  { key: "show_payment", label: "Payment method" },
  { key: "show_barcode", label: "Barcode of the number" },
];

function ReceiptEditor() {
  const t = receiptForm.value;
  const key = JSON.stringify(t);
  const [layout, setLayout] = useState<ReceiptLayout | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [logoError, setLogoError] = useState<string | null>(null);
  const { outcome, run, clear } = useOutcome();
  const file = useRef<HTMLInputElement>(null);
  const dirty = receiptForm.dirty;
  const set = (change: Partial<ReceiptTemplate>) => {
    receiptForm.set(change);
    clear();
  };

  const first = useRef(true);
  useEffect(() => {
    let current = true;
    const timer = setTimeout(
      () => {
        call("receipt_preview", { template: t }).then(
          (l) => current && (setLayout(l), setPreviewError(null)),
          (e: unknown) => current && setPreviewError(errorText(e)),
        );
      },
      first.current ? 0 : 150,
    );
    first.current = false;
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [key]);

  return (
    <div class="editor">
      <form
        class="fields"
        onSubmit={(e) => {
          e.preventDefault();
          void run(async () => {
            await patchSettings({ template: t });
            receiptForm.forget();
            return "Saved";
          });
        }}
      >
        <div class="logo-line">
          <input
            ref={file}
            type="file"
            accept="image/*"
            class="sr"
            tabIndex={-1}
            aria-hidden="true"
            onChange={async (e) => {
              const f = e.currentTarget.files?.[0];
              e.currentTarget.value = "";
              if (!f) return;
              setLogoError(null);
              try {
                set({ logo: await logoFromFile(f), show_logo: true });
              } catch (x) {
                setLogoError((x as Error).message);
              }
            }}
          />
          <Button onClick={() => file.current?.click()}>{t.logo ? "Change logo" : "Add logo"}</Button>
          {t.logo && <Button onClick={() => set({ logo: null, show_logo: false })}>Remove logo</Button>}
          {logoError && <p class="note bad">{logoError}</p>}
        </div>
        <Field label="Title" placeholder={store.value.store_name} value={t.title} onInput={(title) => set({ title })} hint="Leave empty to use the shop name." />
        <Field label="Under the title" lines={3} placeholder={"Address\nPhone\nVAT number"} value={t.header} onInput={(header) => set({ header })} />
        <Field label="At the bottom" lines={2} placeholder="Return policy, opening hours" value={t.footer} onInput={(footer) => set({ footer })} />
        <Choice<PaperWidth>
          label="Paper width"
          value={t.paper}
          options={[
            { value: "mm80", label: "80 mm" },
            { value: "mm58", label: "58 mm" },
          ]}
          onChange={(paper) => set({ paper })}
        />
        <fieldset class="toggles">
          <legend>Show on the receipt</legend>
          {t.logo && <Switch label="Logo" checked={t.show_logo} onChange={(v) => set({ show_logo: v })} />}
          {TOGGLES.map((x) => (
            <Switch key={x.key} label={x.label} checked={t[x.key]} onChange={(v) => set({ [x.key]: v })} />
          ))}
        </fieldset>
        <div class="test-line sticky">
          <Button kind="primary" type="submit" disabled={!dirty}>
            Save receipt
          </Button>
          <Discard form={receiptForm} onDone={clear} />
          <Outcome of={outcome} />
        </div>
      </form>
      <div class="preview" aria-label="Preview">
        {previewError && <p class="note bad">{previewError}</p>}
        {layout && <ReceiptPaper layout={layout} label="Preview of the receipt" />}
      </div>
    </div>
  );
}

function Printers() {
  return (
    <>
      <ReceiptPrinterForm />
      <LabelPrinterForm />
    </>
  );
}

function ReceiptPrinterForm() {
  const p = store.value.receipt_printer;
  const { connection: c, cut, drawer } = receiptPrinterForm.value;
  const { outcome, run, fail, clear } = useOutcome();
  const set = (change: Partial<typeof receiptPrinterForm.value>) => (receiptPrinterForm.set(change), clear());
  return (
    <section class="fields">
      <h2>Receipt printer</h2>
      <ConnectionFields value={c} onChange={(connection) => set({ connection })} />
      <Switch label="Cut the paper after each receipt" checked={cut} onChange={(cut) => set({ cut })} />
      <Switch label="Open the cash drawer" checked={drawer} onChange={(drawer) => set({ drawer })} />
      <TestPrint read={() => readConnection(c)} cut={cut} drawer={drawer} />
      <div class="test-line">
        <Button
          kind="primary"
          onClick={() => {
            const read = readConnection(c);
            if ("missing" in read) return fail(read.missing);
            return run(async () => {
              await patchSettings({ receipt_printer: { connection: read.value, cut, open_drawer: drawer } });
              receiptPrinterForm.forget();
              return "Receipt printer saved";
            });
          }}
        >
          Save receipt printer
        </Button>
        <Discard form={receiptPrinterForm} onDone={clear} />
        {p && (
          <Button
            onClick={() =>
              run(async () => {
                await patchSettings({ clear_receipt_printer: true });
                receiptPrinterForm.forget();
                return "Receipt printer removed";
              })
            }
          >
            Remove
          </Button>
        )}
        <Outcome of={outcome} />
      </div>
      {p && <AutoPrint />}
    </section>
  );
}

function AutoPrint() {
  const { outcome, run } = useOutcome();
  return (
    <>
      <Switch
        label="Print every receipt when it is issued"
        checked={store.value.auto_print}
        onChange={(v) => void run(async () => (await patchSettings({ auto_print: v }), null))}
      />
      <Outcome of={outcome} />
    </>
  );
}

function LabelPrinterForm() {
  const p = store.value.label_printer;
  const { connection: c, language, w, h } = labelPrinterForm.value;
  const { outcome, run, fail, clear } = useOutcome();
  const set = (change: Partial<typeof labelPrinterForm.value>) => (labelPrinterForm.set(change), clear());
  return (
    <section class="fields">
      <h2>Label printer</h2>
      <ConnectionFields value={c} onChange={(connection) => set({ connection })} />
      <Select
        label="Kind of printer"
        value={language}
        options={[
          { value: "zpl", label: "Label printer (ZPL, like Zebra)" },
          { value: "esc_pos", label: "Receipt printer with label paper (ESC/POS)" },
        ]}
        onChange={(language) => set({ language })}
      />
      <div class="pair">
        <Field label="Label width" numeric suffix="mm" value={w} onInput={(w) => set({ w })} />
        <Field label="Label height" numeric suffix="mm" value={h} onInput={(h) => set({ h })} />
      </div>
      <div class="test-line">
        <Button
          kind="primary"
          onClick={() => {
            const read = readConnection(c);
            const width_mm = parseCount(w);
            const height_mm = parseCount(h);
            if ("missing" in read) return fail(read.missing);
            if (!width_mm || !height_mm || width_mm < 15 || height_mm < 10) return fail("Measure the label in millimetres, like 50 by 30");
            return run(async () => {
              await patchSettings({ label_printer: { connection: read.value, language, width_mm, height_mm } });
              labelPrinterForm.forget();
              return "Label printer saved. Print a label from any item in Stock.";
            });
          }}
        >
          Save label printer
        </Button>
        <Discard form={labelPrinterForm} onDone={clear} />
        {p && (
          <Button
            onClick={() =>
              run(async () => {
                await patchSettings({ clear_label_printer: true });
                labelPrinterForm.forget();
                return "Label printer removed";
              })
            }
          >
            Remove
          </Button>
        )}
        <Outcome of={outcome} />
      </div>
    </section>
  );
}

function Phone() {
  const [on, setOn] = useState(false);
  const [last, setLast] = useState<string | null>(null);
  useScans(setLast, 1);
  return (
    <div class="fields">
      <p class="lead">Scan with a phone’s camera. Codes go to whatever is open here: Stock, Add item or Sell.</p>
      {on ? <Pairing /> : <Button kind="primary" onClick={() => setOn(true)}>Connect a phone</Button>}
      <p class="note ok" role="status">
        {last ? `Got ${last}` : ""}
      </p>
    </div>
  );
}

function LookupSwitch() {
  const { outcome, run } = useOutcome();
  return (
    <div class="fields">
      <Switch
        label="Look up new barcodes online"
        checked={store.value.lookup_enabled}
        hint="When you add an item, its barcode is sent to open product lists to fill in the name, brand and size. Nothing else is sent."
        onChange={(v) => void run(async () => (await patchSettings({ lookup_enabled: v }), null))}
      />
      <Outcome of={outcome} />
    </div>
  );
}

export function syncSentence(s: SyncStatus | null): string {
  if (!s) return "Checking the server";
  const waiting = s.pending ? ` ${s.pending} ${s.pending === 1 ? "change is" : "changes are"} waiting to be sent.` : "";
  const when = s.last_synced_at ? ` Last synced ${formatWhen(s.last_synced_at)}.` : "";
  switch (s.state) {
    case "local":
      return "Not connected to a server.";
    case "idle":
      return `Everything is up to date.${waiting}${when}`;
    case "syncing":
      return "Syncing now.";
    case "offline":
      return `The server cannot be reached. Keep selling, it catches up by itself.${waiting}${when}`;
    case "error":
      return `${s.message ?? "Syncing stopped with a problem."}${waiting}${when}`;
  }
}

function Server() {
  const s = store.value;
  const { url, token } = serverForm.value;
  const [info, setInfo] = useState<ServerInfo | null>(null);
  const { outcome, run, clear } = useOutcome();
  useEffect(() => {
    if (s.storage_mode === "server") void call("sync_status", {}).then((x) => (sync.value = x), () => {});
  }, [s.storage_mode]);

  if (s.storage_mode === "server") {
    const st = sync.value;
    return (
      <div class="fields">
        <p class="lead">
          Connected to <strong class="address">{s.server_url}</strong>
        </p>
        <p class={st?.state === "error" ? "bad" : st?.state === "offline" ? "warn" : ""} role="status">
          {syncSentence(st)}
        </p>
        <div class="test-line">
          <Button
            kind="primary"
            busyLabel="Syncing"
            onClick={() =>
              run(async () => {
                sync.value = await call("sync_now", {});
                return null;
              })
            }
          >
            Sync now
          </Button>
          <Button
            onClick={async () => {
              const pending = sync.value?.pending ?? 0;
              const a = await ask({
                title: "Disconnect from the server?",
                body: `This PC keeps its own copy of everything. Changes made here no longer reach the other tills.${pending ? ` ${pending} unsent changes stay on this PC.` : ""}`,
                confirm: "Disconnect",
                danger: true,
              });
              if (a !== "confirm") return;
              await run(async () => {
                settings.value = await call("server_disconnect", {});
                sync.value = null;
                return "Disconnected";
              });
            }}
          >
            Disconnect
          </Button>
        </div>
        <Outcome of={outcome} />
      </div>
    );
  }
  const args = () => ({ url: url.trim(), token: token.trim() });
  const changed = () => (setInfo(null), clear());
  return (
    <form
      class="fields"
      onSubmit={(e) => {
        e.preventDefault();
        void run(async () => {
          if (!args().url) throw { kind: "validation", message: "Type the server’s address", field: "url" };
          if (!info) {
            setInfo(await call("server_test", args()));
            return null;
          }
          settings.value = await call("server_connect", args());
          forgetEdits();
          refreshStock();
          return null;
        });
      }}
    >
      <p class="lead">Your stock is on this PC only. Connect to a server to share it between tills.</p>
      <Field label="Server address" placeholder="http://192.168.1.20:4780" value={url} onInput={(v) => (serverForm.set({ url: v }), changed())} />
      <Field label="Access token" type="password" value={token} onInput={(v) => (serverForm.set({ token: v }), changed())} hint="The server prints it when it starts." />
      {info && (
        <p class="note ok" role="status">
          {info.store_name
            ? `The server holds ${info.store_name}. This PC takes over its name, currency and receipt. Your items and stock are kept and merged.`
            : "The server is empty. Everything on this PC is copied to it."}
        </p>
      )}
      <div class="test-line">
        <Button kind="primary" type="submit">
          {info ? (info.store_name ? `Join ${info.store_name}` : "Connect") : "Test connection"}
        </Button>
        <Outcome of={outcome} />
      </div>
    </form>
  );
}

function Appearance() {
  const { outcome, run } = useOutcome();
  return (
    <div class="fields">
      <Choice
        label="Light or dark"
        value={store.value.theme}
        options={[
          { value: "system", label: "Follow Windows" },
          { value: "light", label: "Light" },
          { value: "dark", label: "Dark" },
        ]}
        onChange={(theme) => void run(async () => (await patchSettings({ theme }), null))}
      />
      <p class="note">The colour comes from Windows: Settings, Personalisation, Colours.</p>
      <Outcome of={outcome} />
    </div>
  );
}

const EXPORTS: Array<{ kind: ExportKind; label: string; detail: string }> = [
  { kind: "database", label: "Save a backup", detail: "Everything in one file. This is the one you can restore." },
  { kind: "inventory_csv", label: "Export stock", detail: "Items, prices and counts as CSV, for Excel." },
  { kind: "receipts_csv", label: "Export receipts", detail: "Every receipt as CSV, for your accountant." },
];

function Backup() {
  const restore = useOutcome();
  return (
    <>
      <ul class="exports">
        {EXPORTS.map((x) => (
          <ExportRow key={x.kind} {...x} />
        ))}
      </ul>
      <section class="fields">
        <h2>Restore</h2>
        <p class="lead">Replaces everything in the app with a backup file.</p>
        <Button
          onClick={async () => {
            const a = await ask({
              title: "Replace everything with a backup?",
              body: "All items, stock, receipts and settings on this PC are replaced by what is in the file. Save a backup first if you are not sure.",
              confirm: "Choose backup file",
              danger: true,
            });
            if (a !== "confirm") return;
            await restore.run(async () => {
              if (!(await call("backup_restore", {}))) return "Nothing was changed";
              forgetEdits();
              await boot();
              refreshStock();
              return "Backup restored";
            });
          }}
        >
          Restore a backup
        </Button>
        <Outcome of={restore.outcome} />
      </section>
    </>
  );
}

function ExportRow({ kind, label, detail }: (typeof EXPORTS)[number]) {
  const { outcome, run } = useOutcome();
  return (
    <li>
      <p>{detail}</p>
      <Button
        busyLabel="Saving"
        onClick={() =>
          run(async () => {
            const { path } = await call("export", { kind });
            return path ? `Saved to ${path}` : null;
          })
        }
      >
        {label}
      </Button>
      <Outcome of={outcome} />
    </li>
  );
}
