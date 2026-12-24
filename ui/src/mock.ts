import catalog from "./mock-catalog.json";
import defaultProfile from "./mock-profile.json";
import type { MouseModel, Profile, Status, StoreData } from "./types";

const listeners: Record<string, ((p: unknown) => void)[]> = {};
const emit = (ev: string, p: unknown) => (listeners[ev] ?? []).forEach((cb) => cb(p));
const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v));
const permMode = typeof location !== "undefined" && location.search.includes("perm");

let status: Status = permMode
  ? { connected: false, link: null, model: "x11", detected_model: null, product: null, device_id: null, battery: null, charging: false, dpi_stage: null,
      busy: false, dock_connected: false, needs_permission: true, error: "failed to open device with path /dev/hidraw2: Permission denied (os error 13)" }
  : { connected: true, link: "dongle", model: "x11", detected_model: "x11", product: "2.4G Wireless Device", device_id: 0x55, battery: 70, charging: false,
      dpi_stage: 1, busy: false, dock_connected: true, needs_permission: false, error: null };

const store: StoreData = {
  active: "p1",
  profiles: [{ id: "p1", profile: clone(defaultProfile) as Profile }],
};

export const mock = {
  listen(ev: string, cb: (p: unknown) => void) {
    (listeners[ev] ??= []).push(cb);
  },
  async invoke<T>(cmd: string, a: Record<string, any> = {}): Promise<T> {
    const r = (v: unknown) => clone(v) as T;
    switch (cmd) {
      case "get_catalog": return r({ ...catalog, platform: "linux" });
      case "get_status": return r(status);
      case "set_model":
        status = { ...status, model: a.model as MouseModel };
        emit("device-status", status);
        return r(status);
      case "get_store": return r(store);
      case "save_profile": {
        const e = store.profiles.find((p) => p.id === a.id);
        if (e) e.profile = clone(a.profile);
        return r(null);
      }
      case "create_profile": {
        const id = `p${Date.now()}`;
        const p = clone(a.profile ?? defaultProfile) as Profile;
        p.name = a.name;
        store.profiles.push({ id, profile: p });
        return r(id);
      }
      case "delete_profile":
        if (store.profiles.length <= 1) throw "at least one profile must remain";
        store.profiles = store.profiles.filter((p) => p.id !== a.id);
        if (store.active === a.id) store.active = store.profiles[0].id;
        return r(null);
      case "set_active": store.active = a.id; return r(null);
      case "apply_profile":
      case "reset_device": {
        status = { ...status, busy: true }; emit("device-status", status);
        for (let i = 1; i <= 5; i++) {
          await new Promise((res) => setTimeout(res, 220));
          emit("apply-progress", { done: i, total: 5 });
        }
        status = { ...status, busy: false }; emit("device-status", status);
        return r(5);
      }
      case "read_from_device": return r(store.profiles.find((p) => p.id === store.active)!.profile);
      case "sync_dock_clock":
        await new Promise((res) => setTimeout(res, 150));
        return r(null);
      case "upload_dock_image": {
        status = { ...status, busy: true }; emit("device-status", status);
        for (let i = 1; i <= 10; i++) {
          await new Promise((res) => setTimeout(res, 80));
          emit("apply-progress", { done: i, total: 10 });
        }
        status = { ...status, busy: false }; emit("device-status", status);
        return r(586);
      }
      case "fix_permissions":
        await new Promise((res) => setTimeout(res, 600));
        status = { ...status, needs_permission: false, error: null, connected: true, link: "dongle", battery: 80 };
        emit("device-status", status);
        return r(null);
      case "preview_packets": return r([["(mock)", "run inside Tauri to see real bytes"]]);
      case "measure_report_timing": {
        const duration = Math.min(30000, Math.max(1000, Number(a.durationMs) || 10000));
        const steps = 20;
        for (let i = 1; i <= steps; i++) {
          await new Promise((res) => setTimeout(res, 25));
          emit("report-timing-progress", { reports: Math.round(((duration / 1000) * i / steps)), elapsed_ms: Math.round((duration * i) / steps) });
        }
        const histogram = Array(61).fill(0);
        histogram[20] = Math.round(duration / 1000) - 1;
        return r({
          supported: true,
          duration_ms: duration,
          reports: Math.round(duration / 1000),
          average_hz: 1000,
          interval_us: { min: 997, median: 1000, p95: 1004, p99: 1008, p99_9: 1011, max: 1012, mean: 1000, stdev: 1.9 },
          gaps_gt_1ms: 0,
          gaps_gt_2ms: 0,
          gaps_gt_5ms: 0,
          gaps_gt_8ms: 0,
          gaps_gt_10ms: 0,
          gaps_gt_16ms: 0,
          foreground_ratio: 1,
          rim_input_reports: Math.round(duration / 1000),
          rim_inputsink_reports: 0,
          ignored_reports: 0,
          histogram,
          device_name: "mock mouse",
          warning: null,
          log_path: "mock://report-timing.log",
          detail_path: "mock://report-timing-detail.json",
        });
      }
    }
    throw `mock: unknown command ${cmd}`;
  },
};
