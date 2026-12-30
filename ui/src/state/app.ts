// What the whole window shares: settings, theme, which screen is open, sync and phones.
import { computed, effect, signal } from "@preact/signals";
import { call, errorText, onEvent, type PhoneSession, type Settings, type SettingsPatch, type SyncStatus, type SystemTheme } from "../ipc/client";
import { applyTheme } from "../theme/theme";
import { deliverScan } from "./scans";

export type View = "stock" | "sell" | "receipts" | "settings";
export type SettingsSection =
  | "store" | "receipt" | "printers" | "phone" | "lookup" | "server" | "appearance" | "backup";

export const settings = signal<Settings | null>(null);
export const systemTheme = signal<SystemTheme>({ accent: null, dark: false });
export const version = signal("");
export const bootError = signal<string | null>(null);
export const view = signal<View>("stock");
export const settingsSection = signal<SettingsSection>("store");
export const sync = signal<SyncStatus | null>(null);
export const phone = signal<PhoneSession | null>(null);
let phoneStarted = 0;
export async function startPhone(): Promise<void> {
  phone.value = await call("phone_start", {});
  phoneStarted = Date.now();
}
/** Counts up when data changed underneath the UI. */
export const dataVersion = signal(0);

/** Settings, once booted. Components below the boot screen can rely on it. */
export const store = computed<Settings>(() => settings.value as Settings);
export const currency = computed(() => store.value.currency);

/** One line at the bottom of the window, for things that have no other place to appear. */
export const notice = signal<{ text: string; id: number } | null>(null);
let noticeTimer: ReturnType<typeof setTimeout> | undefined;
export function say(text: string): void {
  notice.value = { text, id: (notice.peek()?.id ?? 0) + 1 };
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => (notice.value = null), 6000);
}

export async function boot(): Promise<void> {
  try {
    const info = await call("boot", {});
    systemTheme.value = info.system_theme;
    settings.value = info.settings;
    version.value = info.version;
    bootError.value = null;
    if (info.settings.storage_mode === "server") void refreshSync();
  } catch (e) {
    bootError.value = errorText(e);
  }
}

export async function refreshSync(): Promise<void> {
  try {
    sync.value = await call("sync_status", {});
  } catch {
    // The next `sync` event fills it in.
  }
}

export async function patchSettings(patch: SettingsPatch): Promise<void> {
  settings.value = await call("settings_update", patch);
}

export function openSettings(section: SettingsSection): void {
  settingsSection.value = section;
  view.value = "settings";
}

export function start(): void {
  effect(() => applyTheme(systemTheme.value, settings.value?.theme ?? "system"));
  onEvent((e) => {
    switch (e.type) {
      case "scan":
        return deliverScan(e.scan);
      case "phone_session":
        // Starting again ends the old session; its goodbye must not hide the new one.
        if (e.session || Date.now() - phoneStarted > 1500) phone.value = e.session;
        return;
      case "sync":
        sync.value = e.status;
        return;
      case "data_changed":
        dataVersion.value++;
        return;
      case "settings_changed":
        settings.value = e.settings;
        return;
      case "theme":
        systemTheme.value = e.theme;
    }
  });
  void boot();
}
