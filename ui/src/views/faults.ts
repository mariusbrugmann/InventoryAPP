// A save that did not go through shows why, wherever the form was scrolled to.
import { useLayoutEffect, useState } from "preact/hooks";

/** Returns what to call once the messages are set. */
export function useFaultFocus(root: { current: HTMLElement | null }): () => void {
  const [fault, setFault] = useState(0);
  useLayoutEffect(() => {
    if (!fault) return;
    const field = root.current?.querySelector<HTMLElement>('[aria-invalid="true"]');
    if (field) field.focus();
    else root.current?.querySelector(".fields [role=alert], .fields .outcome.bad")?.scrollIntoView({ block: "nearest" });
  }, [fault]);
  return () => setFault((n) => n + 1);
}
