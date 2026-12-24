import type { Catalog, MouseModel, Profile, ReportTiming, Status, StoreData } from "./types";
import { mock } from "./mock";

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!inTauri) return mock.invoke<T>(cmd, args);
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export async function on<T>(event: string, cb: (payload: T) => void): Promise<void> {
  if (!inTauri) return mock.listen(event, cb as (p: unknown) => void);
  const { listen } = await import("@tauri-apps/api/event");
  await listen<T>(event, (e) => cb(e.payload));
}

export async function windowAction(action: "minimize" | "maximize" | "close" | "drag") {
  if (!inTauri) return;
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const w = getCurrentWindow();
  if (action === "minimize") await w.minimize();
  else if (action === "maximize") await w.toggleMaximize();
  else if (action === "close") await w.close();
  else await w.startDragging();
}

export const api = {
  isMock: !inTauri,
  catalog: () => call<Catalog>("get_catalog"),
  status: () => call<Status>("get_status"),
  setModel: (model: MouseModel) => call<Status>("set_model", { model }),
  store: () => call<StoreData>("get_store"),
  saveProfile: (id: string, profile: Profile) => call<void>("save_profile", { id, profile }),
  createProfile: (name: string, profile?: Profile) => call<string>("create_profile", { name, profile: profile ?? null }),
  deleteProfile: (id: string) => call<void>("delete_profile", { id }),
  setActive: (id: string) => call<void>("set_active", { id }),
  apply: (id: string, full: boolean) => call<number>("apply_profile", { id, full }),
  reset: () => call<void>("reset_device"),
  readFromDevice: () => call<Profile>("read_from_device"),
  syncDockClock: (year: number, month: number, day: number, hour: number, minute: number, second: number) =>
    call<void>("sync_dock_clock", { year, month, day, hour, minute, second }),
  uploadDockImage: (slot: number, rgba: number[]) => call<number>("upload_dock_image", { slot, rgba }),
  fixPermissions: () => call<void>("fix_permissions"),
  preview: (profile: Profile) => call<[string, string][]>("preview_packets", { profile }),
  measureReportTiming: (durationMs: number) => call<ReportTiming>("measure_report_timing", { durationMs }),
};
