export interface Rgb { r: number; g: number; b: number }
export interface DpiStage { enabled: boolean; dpi: number; color: Rgb }
export type PollingRate = "hz125" | "hz250" | "hz500" | "hz1000" | "hz2000" | "hz4000" | "hz8000";
export type Link = "wired" | "dongle" | "ble";
export type MouseModel = "x6" | "x11" | "x1" | "x11_pro" | "x11_se" | "aj159" | "aj159_pro" | "aj159_apex";
export type ProtocolFamily = "attack_shark" | "royuan_pan1080" | "compx_ajazz";

export interface PhysicalButton {
  number: number;
  slot: number;
  key: string;
}

export interface ModelSpec {
  id: MouseModel;
  protocol: ProtocolFamily;
  name: string;
  short_name: string;
  sensor: string;
  dpi_min: number;
  dpi_max: number;
  dpi_step_low: number;
  dpi_split: number;
  dpi_step_high: number;
  max_polling_hz: number;
  has_lod: boolean;
  has_motion_sync: boolean;
  has_dock_screen: boolean;
  dock_screen_width: number;
  dock_screen_height: number;
  dock_screen_slots: number;
  vendor_ids: number[];
  wired_pids: number[];
  dongle_pids: number[];
  ble_pids: number[];
  device_ids: number[];
  physical_buttons: PhysicalButton[];
}

export type ButtonAction =
  | { type: "function"; id: number }
  | { type: "shortcut"; modifiers: number; key: number }
  | { type: "macro" }
  | { type: "unassigned" };

export interface MacroEvent { code: number; down: boolean; delay_ms: number }
export interface Macro { name: string; loops: number; repeat_mode: number; kind: number; events: MacroEvent[] }
export interface ButtonBinding { action: ButtonAction; macro_def?: Macro | null }

export interface Profile {
  name: string;
  dpi: { stages: DpiStage[]; current: number };
  polling: PollingRate;
  lighting: { mode: number; brightness: number; speed: number; color: Rgb };
  ble_light_mode: number;
  power: { sleep_half_minutes: number; deep_sleep_minutes: number };
  sensor: { lift_off: number; ripple_control: boolean; angle_snap: boolean; motion_sync: boolean; debounce: number };
  buttons: ButtonBinding[];
}

export interface ProfileEntry { id: string; profile: Profile }
export interface StoreData { active: string; profiles: ProfileEntry[]; last_applied?: Profile | null }

export interface Status {
  connected: boolean;
  link: Link | null;
  model: MouseModel;
  detected_model: MouseModel | null;
  product: string | null;
  device_id: number | null;
  battery: number | null;
  charging: boolean;
  dpi_stage: number | null;
  busy: boolean;
  dock_connected: boolean;
  needs_permission: boolean;
  error: string | null;
}

export interface IntervalStats {
  min: number;
  median: number;
  p95: number;
  p99: number;
  p99_9: number;
  max: number;
  mean: number;
  stdev: number;
}

export interface ReportTiming {
  supported: boolean;
  duration_ms: number;
  reports: number;
  average_hz: number;
  interval_us: IntervalStats;
  gaps_gt_1ms: number;
  gaps_gt_2ms: number;
  gaps_gt_5ms: number;
  gaps_gt_8ms: number;
  gaps_gt_10ms: number;
  gaps_gt_16ms: number;
  foreground_ratio: number;
  rim_input_reports: number;
  rim_inputsink_reports: number;
  ignored_reports: number;
  histogram: number[];
  device_name: string | null;
  warning: string | null;
  log_path: string | null;
  detail_path: string | null;
}

export interface ReportTimingProgress { reports: number; elapsed_ms: number }

export interface ActionInfo { id: number; key: string; category: string; confirmed: boolean }
export interface KeyInfo { usage: number; name: string }
export interface Catalog {
  actions: ActionInfo[];
  keys: KeyInfo[];
  mouse_codes: KeyInfo[];
  light_modes: string[];
  physical_buttons: PhysicalButton[];
  models: ModelSpec[];
  platform: string;
}
