import { useEffect, useState } from "preact/hooks";
import { call, errorText, type PrinterConnection } from "../ipc/client";
import { parseCount } from "../lib/money";
import { Choice, Field, Select } from "./controls";

export interface ConnectionDraft {
  type: "system" | "network";
  name: string;
  host: string;
  port: string;
}

export const connectionDraft = (c: PrinterConnection | null | undefined): ConnectionDraft => ({
  type: c?.type ?? "system",
  name: c?.type === "system" ? c.name : "",
  host: c?.type === "network" ? c.host : "",
  port: c?.type === "network" ? String(c.port) : "9100",
});

/** Null, with the reason, until it could reach a printer. */
export function readConnection(d: ConnectionDraft): { value: PrinterConnection } | { missing: string } {
  if (d.type === "system") return d.name ? { value: { type: "system", name: d.name } } : { missing: "Choose a printer first" };
  const port = parseCount(d.port);
  if (!d.host.trim()) return { missing: "Type the printer’s address first" };
  if (port === null || port < 1 || port > 65535) return { missing: "The port is a number, usually 9100" };
  return { value: { type: "network", host: d.host.trim(), port } };
}

export function ConnectionFields({ value, onChange }: { value: ConnectionDraft; onChange: (v: ConnectionDraft) => void }) {
  const [printers, setPrinters] = useState<string[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    call("printers_list", {}).then(setPrinters, (e: unknown) => {
      setPrinters([]);
      setError(errorText(e));
    });
  }, []);
  const names = value.name && printers && !printers.includes(value.name) ? [value.name, ...printers] : (printers ?? []);
  return (
    <>
      <Choice
        label="How the printer is connected"
        hideLabel
        value={value.type}
        options={[
          { value: "system", label: "Windows printer" },
          { value: "network", label: "Network address" },
        ]}
        onChange={(type) => onChange({ ...value, type })}
      />
      {value.type === "system" ? (
        printers && names.length === 0 ? (
          <p class={`note ${error ? "bad" : ""}`}>{error ?? "Windows has no printers. Connect one, then come back to this page."}</p>
        ) : (
          <Select
            label="Printer"
            value={value.name}
            options={[{ value: "", label: printers ? "Choose a printer" : "Looking for printers" }, ...names.map((n) => ({ value: n, label: n }))]}
            onChange={(name) => onChange({ ...value, name })}
          />
        )
      ) : (
        <div class="pair address">
          <Field label="Address" placeholder="192.168.1.50" value={value.host} onInput={(host) => onChange({ ...value, host })} />
          <Field label="Port" numeric value={value.port} onInput={(port) => onChange({ ...value, port })} />
        </div>
      )}
    </>
  );
}
