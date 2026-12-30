import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import { Button, Choice, Field, Outcome, Switch, useOutcome } from "../components/controls";
import { CurrencyFields, currencyProblem, PRESETS } from "../components/CurrencyFields";
import { Mark } from "../components/Icon";
import { Pairing } from "../components/Pairing";
import { ConnectionFields, connectionDraft, readConnection } from "../components/PrinterForm";
import { ReceiptPaper } from "../components/ReceiptPaper";
import { call, errorField, errorText, type Currency, type LayoutBlock, type ReceiptPrinter, type ServerInfo } from "../ipc/client";
import { formatMoney, formatPercent, formatPlain, parseCount, parsePercent } from "../lib/money";
import { phone, settings, view } from "../state/app";
import { useScans } from "../state/scans";

type Step = "name" | "where" | "money" | "low" | "devices";

const suggestedVat = (code: string) => (["DKK", "SEK", "NOK"].includes(code) ? "25" : "0");

export function Setup() {
  const [step, setStep] = useState<Step>("name");
  const [name, setName] = useState("");
  const [where, setWhere] = useState<"local" | "server">("local");
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("");
  const [info, setInfo] = useState<ServerInfo | null>(null);
  const [currency, setCurrency] = useState<Currency>(PRESETS[0] as Currency);
  const [vat, setVat] = useState<string | null>(null);
  const [low, setLow] = useState("5");
  const [printer, setPrinter] = useState(connectionDraft(null));
  const [printerOpen, setPrinterOpen] = useState(false);
  const [phoneOpen, setPhoneOpen] = useState(false);
  const [cut, setCut] = useState(true);
  const [drawer, setDrawer] = useState(false);
  const [error, setError] = useState<{ field: string | null; text: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const form = useRef<HTMLFormElement>(null);

  const joining = where === "server" ? (info?.store_name ?? null) : null;
  const steps: Step[] = joining ? ["name", "where", "devices"] : ["name", "where", "money", "low", "devices"];
  const at = steps.indexOf(step);
  const vatText = vat ?? suggestedVat(currency.code);
  const err = (field: string) => (error?.field === field ? error.text : null);
  const fail = (field: string | null, text: string) => (setError({ field, text }), false);

  useLayoutEffect(() => {
    // The first field of a step, its chosen option, or else the button, so Enter always continues.
    const first = form.current?.querySelector<HTMLElement>("input:checked, input:not([type=radio]):not([type=checkbox])");
    (first ?? form.current?.querySelector<HTMLElement>("button[type=submit]"))?.focus();
  }, [step]);

  // On a small screen the answer can land below the fold.
  const answer = useRef<HTMLParagraphElement>(null);
  useEffect(() => answer.current?.scrollIntoView({ block: "nearest" }), [info, error]);

  const test = async (): Promise<ServerInfo | null> => {
    if (!url.trim()) return fail("url", "Type the server’s address"), null;
    setError(null);
    setBusy(true);
    try {
      const found = await call("server_test", { url: url.trim(), token: token.trim() });
      setInfo(found);
      return found;
    } catch (e) {
      const f = errorField(e);
      fail(f === "url" || f === "token" ? f : "server", errorText(e));
      return null;
    } finally {
      setBusy(false);
    }
  };

  const finish = async () => {
    const wanted = printerOpen ? readConnection(printer) : null;
    const receipt_printer: ReceiptPrinter | null = wanted && "value" in wanted ? { connection: wanted.value, cut, open_drawer: drawer } : null;
    setBusy(true);
    setError(null);
    try {
      const next = await call("setup_complete", {
        store_name: joining ?? name.trim(),
        currency,
        default_low_stock_threshold: parseCount(low) ?? 5,
        default_tax_rate_bp: parsePercent(vatText) ?? 0,
        server: where === "server" ? { url: url.trim(), token: token.trim() } : null,
        receipt_printer,
      });
      if (phone.peek()) {
        void call("phone_stop", {}).catch(() => {});
        phone.value = null;
      }
      view.value = "stock";
      settings.value = next;
    } catch (e) {
      fail("finish", errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const next = async () => {
    if (busy) return;
    setError(null);
    if (step === "name" && !name.trim()) return fail("name", "Type the name customers know");
    if (step === "where" && where === "server" && !info) {
      const found = await test();
      // Joining changes what happens next, so let it be read first.
      if (!found || found.store_name) return;
    }
    if (step === "money") {
      const p = currencyProblem(currency);
      if (p) return fail("currency", p);
      if (parsePercent(vatText) === null) return fail("vat", "Type a percentage from 0 to 100, like 25");
    }
    if (step === "low") {
      const n = parseCount(low);
      if (n === null || n < 0) return fail("low", "Type a whole number, 0 or more");
    }
    if (step === "devices") {
      const wanted = printerOpen ? readConnection(printer) : null;
      if (wanted && "missing" in wanted) return fail("printer", `${wanted.missing}, or turn the printer off`);
      return finish();
    }
    setStep(steps[at + 1] as Step);
  };

  const lowN = parseCount(low);
  return (
    <main class="setup">
      <form
        ref={form}
        onSubmit={(e) => {
          e.preventDefault();
          void next();
        }}
      >
        <header>
          <Mark size={28} />
          <p>
            Set up your shop <span>{`Step ${at + 1} of ${steps.length}`}</span>
          </p>
        </header>
        <div class="setup-step" key={step}>
          {step === "name" && (
            <>
              <h1>What is your shop called?</h1>
              <Field
                label="Shop name"
                value={name}
                error={err("name")}
                maxLength={60}
                hint="It goes at the top of every receipt. You can change it later."
                onInput={(v) => (setName(v), setError(null))}
              />
            </>
          )}
          {step === "where" && (
            <>
              <h1>Where should your stock be kept?</h1>
              <Choice
                label="Where your stock is kept"
                hideLabel
                stacked
                value={where}
                options={[
                  { value: "local", label: "On this PC only", detail: "Everything works without internet. You can connect a server later and keep it all." },
                  { value: "server", label: "Connect to a server", detail: "For several tills sharing one stock. You need its address and access token." },
                ]}
                onChange={(v) => (setWhere(v), setError(null))}
              />
              {where === "server" && (
                <div class="fields">
                  <Field
                    label="Server address"
                    placeholder="http://192.168.1.20:4780"
                    value={url}
                    error={err("url")}
                    onInput={(v) => (setUrl(v), setInfo(null), setError(null))}
                  />
                  <Field
                    label="Access token"
                    type="password"
                    value={token}
                    error={err("token")}
                    hint="The server prints it when it starts."
                    onInput={(v) => (setToken(v), setInfo(null), setError(null))}
                  />
                  <div class="test-line">
                    <Button onClick={test} busy={busy} busyLabel="Testing">
                      Test connection
                    </Button>
                    <p ref={answer} class={`note ${err("server") ? "bad" : info ? "ok" : ""}`} role="status">
                      {err("server") ??
                        (info
                          ? info.store_name
                            ? `Connected. It already holds ${info.store_name}. This till will join it and use its name, currency and receipt.`
                            : "Connected. The server is empty, so your shop starts there."
                          : "")}
                    </p>
                  </div>
                </div>
              )}
            </>
          )}
          {step === "money" && (
            <>
              <h1>How do your prices work?</h1>
              <div class="fields">
                <CurrencyFields value={currency} onChange={(c) => (setCurrency(c), setError(null))} />
                {err("currency") && <p class="note bad">{err("currency")}</p>}
                <Field
                  label="Usual VAT rate"
                  numeric
                  suffix="%"
                  class="short"
                  value={vatText}
                  error={err("vat")}
                  hint="Prices you type include VAT. Single items can have another rate."
                  onInput={(v) => (setVat(v), setError(null))}
                />
              </div>
            </>
          )}
          {step === "low" && (
            <>
              <h1>When is something running low?</h1>
              <Field
                label="Low stock at"
                numeric
                class="short"
                value={low}
                error={err("low")}
                hint={
                  lowN !== null && lowN >= 0
                    ? lowN === 0
                      ? "Items are never marked as low, only as out."
                      : `With ${lowN} bags of coffee left on the shelf, coffee is marked as low. With ${lowN + 1} it is not.`
                    : undefined
                }
                onInput={(v) => (setLow(v), setError(null))}
              />
            </>
          )}
          {step === "devices" && (
            <>
              <h1>Printer and phone</h1>
              <p class="lead">Both are optional. You can set them up any time in Settings.</p>
              <div class="device">
                <Switch label="I have a receipt printer" checked={printerOpen} onChange={(v) => (setPrinterOpen(v), setError(null))} />
                {printerOpen && (
                  <div class="fields">
                    <ConnectionFields value={printer} onChange={(v) => (setPrinter(v), setError(null))} />
                    <Switch label="Cut the paper after each receipt" checked={cut} onChange={setCut} />
                    <Switch label="Open the cash drawer" checked={drawer} onChange={setDrawer} />
                    <TestPrint read={() => readConnection(printer)} cut={cut} drawer={drawer} />
                  </div>
                )}
              </div>
              <div class="device">
                <Switch label="Use a phone as a barcode scanner" checked={phoneOpen} onChange={setPhoneOpen} />
                {phoneOpen && <PhoneTry />}
              </div>
            </>
          )}
        </div>
        <footer>
          {at > 0 && (
            <Button onClick={() => (setError(null), setStep(steps[at - 1] as Step))} disabled={busy}>
              Back
            </Button>
          )}
          <Button kind="primary" type="submit" busy={busy}>
            {step === "devices" ? "Open the shop" : step === "where" && joining ? `Join ${joining}` : "Continue"}
          </Button>
          {(err("finish") ?? err("printer")) && (
            <p class="note bad" role="alert">
              {err("finish") ?? err("printer")}
            </p>
          )}
        </footer>
      </form>
      <aside aria-hidden="true">
        <SetupReceipt name={joining ?? name} currency={currency} vat={joining ? null : vatText} />
      </aside>
    </main>
  );
}

/** The shop's first receipt, filling in as the questions are answered. */
function SetupReceipt({ name, currency, vat }: { name: string; currency: Currency; vat: string | null }) {
  const amount = (n: number) => n * 10 ** Math.max(0, currency.decimals - 2);
  const row = (left: string, minor: number): LayoutBlock => ({ type: "row", left, right: formatPlain(amount(minor), currency.decimals), bold: false, large: false });
  const bp = vat === null ? null : parsePercent(vat);
  const blocks: LayoutBlock[] = [
    { type: "text", text: name.trim() || "Your shop", align: "center", bold: true, large: false },
    { type: "rule" },
    row("Rolled oats 1 kg", 1895),
    row("Dark roast coffee 500 g", 6400),
    row("Matches", 500),
    { type: "rule" },
    { type: "row", left: "Total", right: formatMoney(amount(8795), currency), bold: true, large: true },
    // An example at the usual rate. Other rates are worked out by the backend, on real receipts.
    ...(bp ? [{ ...row(`VAT ${formatPercent(bp)}%`, 1759), ...(bp !== 2500 && { right: "" }) }] : []),
  ];
  return <ReceiptPaper layout={{ columns: 32, blocks }} />;
}

export function TestPrint(p: { read: () => ReturnType<typeof readConnection>; cut: boolean; drawer: boolean }) {
  const { outcome, run, fail } = useOutcome();
  return (
    <div class="test-line">
      <Button
        busyLabel="Printing"
        onClick={() => {
          const c = p.read();
          if ("missing" in c) return fail(c.missing);
          return run(async () => {
            await call("printer_test", { printer: { connection: c.value, cut: p.cut, open_drawer: p.drawer } });
            return "Test receipt printed";
          });
        }}
      >
        Print a test
      </Button>
      <Outcome of={outcome} />
    </div>
  );
}

function PhoneTry() {
  const [code, setCode] = useState<string | null>(null);
  useScans(setCode, 1);
  return (
    <>
      <Pairing />
      <p class="note ok" role="status">
        {code ? `Got ${code}. The phone works.` : ""}
      </p>
    </>
  );
}
