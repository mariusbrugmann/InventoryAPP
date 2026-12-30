// The only file that talks to the backend.
import type { Commands } from "./generated/commands";
import type { ApiError, AppEvent } from "./generated/types";

export type CommandName = keyof Commands;

const inTauri = "__TAURI_INTERNALS__" in globalThis;

function asApiError(e: unknown): ApiError {
  if (typeof e === "object" && e !== null && "message" in e && "kind" in e) return e as ApiError;
  return {
    kind: "internal",
    message: "The app did not get an answer from its own background part. Close it and open it again.",
    field: null,
  };
}

/** Rejects with an `ApiError`, always. */
export async function call<K extends CommandName>(name: K, args: Commands[K]["args"]): Promise<Commands[K]["ret"]> {
  try {
    if (inTauri) {
      const { invoke } = await import("@tauri-apps/api/core");
      return await invoke<Commands[K]["ret"]>("ipc", { name, args });
    }
    const res = await fetch(`/ipc/${name}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(args),
    });
    const body: unknown = await res.json();
    if (!res.ok) throw body;
    return body as Commands[K]["ret"];
  } catch (e) {
    throw asApiError(e);
  }
}

/** Returns a function that stops listening. */
export function onEvent(cb: (e: AppEvent) => void): () => void {
  if (inTauri) {
    let stop: (() => void) | undefined;
    let stopped = false;
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const un = await listen<AppEvent>("app-event", (e) => cb(e.payload));
      if (stopped) un();
      else stop = un;
    });
    return () => {
      stopped = true;
      stop?.();
    };
  }
  const source = new EventSource("/events");
  source.onmessage = (m) => cb(JSON.parse(m.data as string) as AppEvent);
  return () => source.close();
}

export function errorText(e: unknown): string {
  return asApiError(e).message;
}

export function errorField(e: unknown): string | null {
  return asApiError(e).field;
}

export type { Commands } from "./generated/commands";
export type * from "./generated/types";
