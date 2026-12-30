// Where a scan goes: to whatever screen is open.
import { useLayoutEffect, useRef } from "preact/hooks";
import { call, type Scan } from "../ipc/client";
import { BurstBuffer } from "../lib/burst";

type Receiver = (code: string, scan: Scan) => void;
const receivers: Array<{ r: Receiver; level: number }> = [];
let last = "";

export function deliverScan(scan: Scan): void {
  // A host may both answer `scan_burst` and send the event for it.
  const key = `${scan.source} ${scan.code} ${scan.at}`;
  if (key === last) return;
  last = key;
  const top = receivers.reduce<(typeof receivers)[number] | null>((a, b) => (a && a.level > b.level ? a : b), null);
  top?.r(scan.code, scan);
}

/** Screens are level 0, a pane on a screen is 1, a question in front of everything is 2. */
export function useScans(receive: Receiver, level = 0): void {
  const ref = useRef(receive);
  ref.current = receive;
  useLayoutEffect(() => {
    const me = { r: (c: string, s: Scan) => ref.current(c, s), level };
    receivers.push(me);
    return () => void receivers.splice(receivers.indexOf(me), 1);
  }, []);
}

interface FieldBefore {
  field: HTMLInputElement | HTMLTextAreaElement;
  value: string;
  from: number | null;
  to: number | null;
}

function fieldNow(): FieldBefore | null {
  const el = document.activeElement;
  if (!(el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement)) return null;
  return { field: el, value: el.value, from: el.selectionStart, to: el.selectionEnd };
}

/** Takes the scanner's digits back out of the field they landed in. */
function putBack(b: FieldBefore | null): void {
  if (!b || b.field.value === b.value) return;
  const proto = b.field instanceof HTMLInputElement ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype;
  Object.getOwnPropertyDescriptor(proto, "value")?.set?.call(b.field, b.value);
  if (b.from !== null) b.field.setSelectionRange(b.from, b.to);
  b.field.dispatchEvent(new Event("input", { bubbles: true }));
}

/** It was a person after all: do what their Enter or Tab would have done. */
function replay(key: string, target: Element | null): void {
  const el = target ?? document.body;
  const free = el.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
  if (!free) return;
  if (key === "Enter") {
    if (el instanceof HTMLInputElement) el.form?.requestSubmit();
    else if (el instanceof HTMLButtonElement) el.click();
  } else {
    const all = [...document.querySelectorAll<HTMLElement>("input,select,textarea,button,a[href],[tabindex='0']")].filter(
      (n) => !n.hasAttribute("disabled") && n.tabIndex >= 0 && n.offsetParent !== null,
    );
    all[all.indexOf(el as HTMLElement) + 1]?.focus();
  }
}

const buffer = new BurstBuffer<FieldBefore | null>();

/** True while a scanner seems to be typing, so single-key shortcuts should wait. */
export const scannerTyping = (): boolean => buffer.running(performance.now());

export function listenForScanner(): void {
  window.addEventListener(
    "keydown",
    (e) => {
      if (!e.isTrusted) return;
      if (e.ctrlKey || e.altKey || e.metaKey || e.isComposing) return buffer.reset();
      const run = buffer.push(e.key, e.timeStamp, fieldNow);
      if (!run) return;
      // Decide before Enter does anything, then ask.
      e.preventDefault();
      e.stopImmediatePropagation();
      const target = document.activeElement;
      call("scan_burst", { keys: run.keys }).then(
        (scan) => {
          if (!scan) return replay(e.key, target);
          putBack(run.before);
          deliverScan(scan);
        },
        () => replay(e.key, target),
      );
    },
    { capture: true },
  );
}
