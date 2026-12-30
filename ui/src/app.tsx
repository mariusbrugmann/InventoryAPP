import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import { ConfirmHost } from "./components/Confirm";
import { Button } from "./components/controls";
import { Icon, Mark } from "./components/Icon";
import { Pairing } from "./components/Pairing";
import { boot, bootError, dataVersion, notice, openSettings, phone, settings, store, sync, view, type View } from "./state/app";
import { startStock } from "./state/stock";
import { Receipts } from "./views/Receipts";
import { refreshSaleItems, Sell } from "./views/Sell";
import { Settings } from "./views/Settings";
import { Setup } from "./views/Setup";
import { Stock } from "./views/Stock";

export function App() {
  if (bootError.value)
    return (
      <main class="boot-error">
        <Mark size={28} />
        <h1>The shop could not be opened</h1>
        <p>{bootError.value}</p>
        <Button kind="primary" onClick={boot}>
          Try again
        </Button>
      </main>
    );
  if (!settings.value) return null;
  return (
    <>
      {settings.value.setup_complete ? <Shell /> : <Setup />}
      <ConfirmHost />
    </>
  );
}

const TABS: Array<{ view: View; label: string }> = [
  { view: "stock", label: "Stock" },
  { view: "sell", label: "Sell" },
  { view: "receipts", label: "Receipts" },
];

function Shell() {
  startStock();
  useEffect(() => refreshSaleItems(), [dataVersion.value]);
  const v = view.value;
  return (
    <div class="shell">
      <header class="topbar">
        <span class="brand" title={store.value.store_name}>
          <Mark size={20} />
          <span>{store.value.store_name}</span>
        </span>
        <nav aria-label="Main">
          {TABS.map((t) => (
            <button key={t.view} type="button" aria-current={v === t.view ? "page" : undefined} onClick={() => (view.value = t.view)}>
              {t.label}
            </button>
          ))}
        </nav>
        <div class="right">
          <SyncNote />
          <PhoneButton />
          <button type="button" aria-current={v === "settings" ? "page" : undefined} onClick={() => (view.value = "settings")}>
            Settings
          </button>
        </div>
      </header>
      {v === "stock" ? <Stock /> : v === "sell" ? <Sell /> : v === "receipts" ? <Receipts /> : <Settings />}
      <div class="notice" role="status">
        {notice.value && <p key={notice.value.id}>{notice.value.text}</p>}
      </div>
    </div>
  );
}

function SyncNote() {
  if (store.value.storage_mode !== "server") return null;
  const s = sync.value;
  const text = !s
    ? "Syncing"
    : s.state === "error"
      ? "Sync problem"
      : s.state === "offline"
        ? s.pending
          ? `Offline, ${s.pending} waiting`
          : "Offline"
        : s.state === "syncing"
          ? "Syncing"
          : s.pending
            ? `${s.pending} waiting`
            : "Synced";
  return (
    <button type="button" class={s?.state === "error" ? "bad" : s?.state === "offline" ? "warn" : ""} onClick={() => openSettings("server")}>
      {text}
    </button>
  );
}

function PhoneButton() {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const tabbing = useRef(false);
  const n = phone.value?.phones.length ?? 0;
  const close = () => {
    setOpen(false);
    button.current?.focus();
  };
  useLayoutEffect(() => {
    if (!open) return;
    panel.current?.focus();
    const outside = (e: PointerEvent) => {
      const t = e.target as Node;
      if (!panel.current?.contains(t) && !button.current?.contains(t)) setOpen(false);
    };
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      close();
    };
    window.addEventListener("pointerdown", outside);
    window.addEventListener("keydown", esc, { capture: true });
    return () => {
      window.removeEventListener("pointerdown", outside);
      window.removeEventListener("keydown", esc, { capture: true });
    };
  }, [open]);
  return (
    <div
      class="anchor"
      onKeyDown={(e) => (tabbing.current = e.key === "Tab")}
      onFocusOut={(e) => {
        // Tab walks out of the panel and closes it. A scan that moves focus does not.
        const to = e.relatedTarget as Node | null;
        if (tabbing.current && to && !e.currentTarget.contains(to)) setOpen(false);
        tabbing.current = false;
      }}
    >
      <button ref={button} type="button" aria-expanded={open} aria-haspopup="dialog" onClick={() => setOpen(!open)}>
        <Icon name="phone" />
        {n === 0 ? "Phone" : n === 1 ? "1 phone" : `${n} phones`}
      </button>
      {open && (
        <div class="popover" ref={panel} role="dialog" aria-label="Scan with a phone" tabIndex={-1}>
          <h2>Scan with a phone</h2>
          <Pairing onStop={close} />
        </div>
      )}
    </div>
  );
}
