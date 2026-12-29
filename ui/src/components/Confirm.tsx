import { signal } from "@preact/signals";
import { useLayoutEffect, useRef } from "preact/hooks";
import { useScans } from "../state/scans";
import { Button } from "./controls";

interface Question {
  title: string;
  body: string;
  confirm: string;
  danger?: boolean;
  /** A third way out, next to Cancel. */
  other?: string;
}
type Answer = "confirm" | "other" | "cancel";

const open = signal<(Question & { answer: (a: Answer) => void }) | null>(null);

export function ask(q: Question): Promise<Answer> {
  open.peek()?.answer("cancel");
  return new Promise((resolve) => {
    open.value = {
      ...q,
      answer: (a) => {
        open.value = null;
        setTimeout(() => resolve(a)); // once the dialog is gone, so what comes next can take focus
      },
    };
  });
}

export function ConfirmHost() {
  return open.value ? <ConfirmDialog q={open.value} /> : null;
}

function ConfirmDialog({ q }: { q: NonNullable<typeof open.value> }) {
  const ref = useRef<HTMLDialogElement>(null);
  useScans(() => {}, 2); // a scan must not act behind a question
  useLayoutEffect(() => {
    // Focus goes back to where it was afterwards.
    const from = document.activeElement as HTMLElement | null;
    const dialog = ref.current;
    dialog?.showModal();
    return () => {
      dialog?.close(); // everything behind an open dialog refuses focus
      if (from?.isConnected) from.focus();
    };
  }, []);
  return (
    <dialog
      ref={ref}
      aria-labelledby="ask-title"
      aria-describedby="ask-body"
      onCancel={(e) => {
        e.preventDefault();
        q.answer("cancel");
      }}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key !== "Tab") return;
        // showModal alone lets Tab wander off into the window frame.
        const buttons = [...e.currentTarget.querySelectorAll("button")];
        const edge = e.shiftKey ? buttons[0] : buttons.at(-1);
        if (document.activeElement !== edge) return;
        e.preventDefault();
        (e.shiftKey ? buttons.at(-1) : buttons[0])?.focus();
      }}
    >
      <h2 id="ask-title">{q.title}</h2>
      <p id="ask-body">{q.body}</p>
      <div class="actions">
        <Button onClick={() => q.answer("cancel")}>Cancel</Button>
        {q.other && <Button onClick={() => q.answer("other")}>{q.other}</Button>}
        <Button kind={q.danger ? "danger" : "primary"} onClick={() => q.answer("confirm")}>
          {q.confirm}
        </Button>
      </div>
    </dialog>
  );
}
