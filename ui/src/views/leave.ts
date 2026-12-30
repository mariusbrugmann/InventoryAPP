// Unsaved edits in the pane are never dropped without asking.
import { ask } from "../components/Confirm";
import { closePane } from "../state/stock";

interface Unsaved {
  title: string;
  body: string;
  /** Resolves true when it was saved. */
  save: () => Promise<boolean>;
  discard: () => void;
}

let unsaved: (() => Unsaved | null) | null = null;

/** The open pane says how to find out whether it holds unsaved work. */
export function guardPane(check: (() => Unsaved | null) | null): void {
  unsaved = check;
}

export async function canLeavePane(): Promise<boolean> {
  const u = unsaved?.();
  if (!u) return true;
  const answer = await ask({ title: u.title, body: u.body, confirm: "Save", other: "Discard" });
  if (answer === "cancel") return false;
  if (answer === "confirm") return u.save();
  u.discard();
  return true;
}

export async function leavePane(): Promise<boolean> {
  if (!(await canLeavePane())) return false;
  closePane();
  return true;
}
