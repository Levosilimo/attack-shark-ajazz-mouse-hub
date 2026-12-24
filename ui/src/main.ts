import { api, on, windowAction } from "./api";
import { h, hexToRgb, icon, range, rgbToHex, segmented, slider, toast, toggle } from "./dom";
import { codeToHid, modifierBits } from "./hidkeys";
import { i18n, t, tAction, tLight } from "./i18n";
import { icons, logoSvg, mouseArt } from "./icons";
import "./fx/fx.css";
import "./fx/controlEffects.css";
import { mountMagicBento } from "./fx/magicBento";
import { mountStarBorder } from "./fx/starBorder";
import { createBranchedMenu, type BranchedMenu } from "./fx/branchedMenu";
import { mountGhostFibers } from "./fx/ghostFibers.js";
import { mountLetterGlitch } from "./fx/letterGlitch.js";
import type { ButtonAction, ButtonBinding, Catalog, Macro, ModelSpec, MouseModel, PollingRate, Profile, ReportTiming, ReportTimingProgress, Status, StoreData } from "./types";

const VIEWS = ["buttons", "lighting", "dock", "performance", "power", "profiles", "advanced"] as const;
type View = (typeof VIEWS)[number];
const VIEW_KEY = "asmh-view";
const savedView = (): View => {
  try {
    const v = localStorage.getItem(VIEW_KEY);
    return (VIEWS as readonly string[]).includes(v ?? "") ? (v as View) : "buttons";
  } catch { return "buttons"; }
};

const S = {
  view: savedView(),
  catalog: null as unknown as Catalog,
  store: null as unknown as StoreData,
  status: null as unknown as Status,
  profile: null as unknown as Profile,
  slot: 0,
  showHidden: false,
  dirty: false,
  progress: null as null | { done: number; total: number },
  dockSlot: 0,
  dockRgba: null as number[] | null,
  dockPreview: null as string | null,
  reportTimingRunning: false,
  timingProgress: { reports: 0, elapsed_ms: 0 },
  timingResult: null as ReportTiming | null,
  timingError: null as string | null,
};

const STATIC_MODES = [1, 9];
const SLOT_HINT: Record<number, string> = {
  0: "left_click", 1: "right_click", 2: "wheel_click", 3: "dpi_cycle", 4: "dpi_up", 5: "dpi_down",
  6: "forward", 7: "backward", 8: "factory_0x34", 16: "scroll_down", 17: "scroll_up",
};
const SLOT_HINT_X1: Record<number, string> = {
  0: "left_click", 1: "right_click", 2: "wheel_click", 3: "dpi_cycle", 4: "backward", 5: "forward",
  6: "factory_0x34", 16: "scroll_down", 17: "scroll_up",
};

const HISTORY_KEY = "asmh-history";
type Entry = { key: string; text: string };
let history: Entry[] = (() => {
  try { return JSON.parse(localStorage.getItem(HISTORY_KEY) ?? "[]") as Entry[]; } catch { return []; }
})();

function activeSpec(): ModelSpec {
  return S.catalog.models.find((m) => m.id === S.status.model) ?? S.catalog.models[0];
}

function clampDpi(value: number, spec: ModelSpec): number {
  const clamped = Math.min(spec.dpi_max, Math.max(spec.dpi_min, value));
  const step = clamped <= spec.dpi_split ? spec.dpi_step_low : spec.dpi_step_high;
  return Math.min(spec.dpi_max, Math.max(spec.dpi_min, Math.round(clamped / step) * step));
}

function syncProfileToModel(spec: ModelSpec) {
  let adjusted = false;
  for (const st of S.profile.dpi.stages) {
    const next = clampDpi(st.dpi, spec);
    if (next !== st.dpi) {
      st.dpi = next;
      adjusted = true;
    }
  }
  const physSlots = new Set(spec.physical_buttons.map((b) => b.slot));
  if (!S.showHidden && !physSlots.has(S.slot)) {
    S.slot = spec.physical_buttons[0]?.slot ?? 0;
  }
  if (spec.max_polling_hz <= 1000 && (S.profile.polling === "hz2000" || S.profile.polling === "hz4000" || S.profile.polling === "hz8000")) {
    S.profile.polling = "hz1000";
    adjusted = true;
  }
  if (!spec.has_dock_screen && S.view === "dock") {
    S.view = "buttons";
  }
  if (adjusted) {
    changed(false);
  }
}

function logCmd(key: string, text: string) {
  if (history.length && history[history.length - 1].key === key) history.pop();
  history.push({ key, text });
  history = history.slice(-11);
  try { localStorage.setItem(HISTORY_KEY, JSON.stringify(history)); } catch { return renderTerminal(); }
  renderTerminal();
}

let saveTimer: number | undefined;
function changed(rerenderPanel = false, key?: string, text?: string) {
  S.dirty = true;
  if (key && text) logCmd(key, text);
  renderFab();
  if (rerenderPanel) renderPanel();
  clearTimeout(saveTimer);
  saveTimer = window.setTimeout(async () => {
    try { await api.saveProfile(S.store.active, S.profile); }
    catch (e) { toast(String(e), "err"); }
  }, 300);
}

const root = document.getElementById("app")!;
const titlebar = h("header", { class: "titlebar" });
const colLeft = h("div", { class: "col col-left" });
const colMid = h("div", { class: "col col-mid" });
const terminal = h("div", { class: "term" });
const termFx = h("div", { class: "term-fx" });
const termBox = h("div", { class: "term-box" }, termFx, terminal);
let menu: BranchedMenu | null = null;
let shownView: View | null = null;
const fab = h("footer", { class: "footer" });
const board = h("main", { class: "board" }, colLeft, colMid);
const footLeft = h("div", { class: "foot-left" });
const resetBtn = h("button", { class: "ghost", onclick: async () => {
  if (!confirm(t("reset_confirm"))) return;
  try { await api.reset(); S.dirty = false; logCmd("reset", "device reset --factory"); await reloadStore(); toast(t("applied")); }
  catch (e) { toast(String(e), "err"); }
} });
const applyLabel = h("span");
const applyIcon = h("span", { class: "ico", "aria-hidden": "true" });
const applyBtn = h("button", { type: "button", class: "apply star-border", onclick: () => apply(false) }, applyIcon, applyLabel);
fab.append(footLeft, h("div", { class: "foot-right" }, resetBtn, applyBtn));
root.append(titlebar, board, fab);
mountMagicBento(board);
mountStarBorder(applyBtn);

titlebar.addEventListener("mousedown", (e) => {
  if ((e.target as HTMLElement).closest("button, select, .status")) return;
  if (e.detail === 2) windowAction("maximize");
  else windowAction("drag");
});

function renderAll() {
  renderTitlebar();
  renderLeft();
  renderPanel();
  renderFab();
}

function linkIcon(l: Status["link"]) {
  return l === "wired" ? "wired" : l === "ble" ? "ble" : "dongle";
}

function currentColor() {
  const d = S.profile.dpi;
  return rgbToHex((d.stages[S.status.dpi_stage ?? d.current] ?? d.stages[0]).color);
}

function renderTitlebar() {
  const st = S.status;
  const spec = activeSpec();
  const detectedSpec = st.detected_model
    ? S.catalog.models.find((m) => m.id === st.detected_model) ?? null
    : null;
  const batt = st.battery;
  titlebar.replaceChildren(
    h("div", { class: "brand" },
      h("div", { class: "logo", style: `--logo-led:${currentColor()}`, html: logoSvg }),
      h("div", {}, h("strong", {}, t("app_title")), h("small", {}, `${spec.name} · ${spec.sensor}`))),
    h("div", { class: "tb-right" },
      h("div", {
        class: "model-badge",
        role: "status",
        title: detectedSpec ? `${detectedSpec.name} · ${detectedSpec.sensor}` : t("model_detected"),
      }, `${t("model_detected")}: `, h("strong", {}, detectedSpec ? detectedSpec.short_name : "--")),
      h("div", { class: `status ${st.connected ? "ok" : "wait"}` },
        h("span", { class: "seg-cell" }, st.connected ? icon(linkIcon(st.link)) : h("i", { class: "dot" }),
          st.connected ? t(`link_${st.link}`) : t("searching")),
        st.connected && batt !== null
          ? h("span", { class: `seg-cell batt ${batt <= 20 ? "low" : ""}`, title: t("battery") },
            h("span", { class: "batt-bar" }, h("i", { style: `width:${batt}%` })), `${batt}%`,
            st.charging ? h("small", {}, ` · ${t("charging")}`) : null)
          : st.connected && st.device_id !== null
            ? h("span", { class: "seg-cell batt unknown", title: t("battery_unknown") },
              h("span", { class: "batt-bar" }), "?%")
            : null,
        st.connected && st.dpi_stage !== null
          ? h("span", { class: "seg-cell" }, `${S.profile.dpi.stages[st.dpi_stage]?.dpi ?? "-"} DPI`)
          : null,
        api.isMock ? h("span", { class: "seg-cell mock" }, t("mock_mode")) : null,
      ),
      h("select", {
        class: "lang",
        onchange: (e: Event) => { i18n.set((e.target as HTMLSelectElement).value as "es" | "en"); renderAll(); },
      }, h("option", { value: "es", selected: i18n.lang === "es" }, "ES"), h("option", { value: "en", selected: i18n.lang === "en" }, "EN")),
      h("button", { class: "win", title: "-", onclick: () => windowAction("minimize") }, icon("minimize")),
      h("button", { class: "win", title: "[]", onclick: () => windowAction("maximize") }, icon("maximize")),
      h("button", { class: "win close", title: "x", onclick: () => windowAction("close") }, icon("close")),
    ),
  );
}

function renderFab() {
  const busy = S.status.busy;
  const p = S.progress;
  const pct = busy && p ? Math.round((p.done / p.total) * 100) : 0;
  const state = busy
    ? (S.reportTimingRunning ? `${t("timing_running")}...` : `${t("applying")}... ${pct}%`)
    : S.dirty ? t("unsaved") : t("up_to_date");
  fab.className = `footer ${S.dirty ? "dirty" : ""} ${busy ? "busy" : ""}`;
  footLeft.replaceChildren(
    h("span", { class: "term-glyph" }, ">_"),
    h("i", { class: `mark ${busy || S.dirty ? "warn" : "ok"}` }),
    h("span", { class: "fab-state" }, state),
    ...(busy && !S.reportTimingRunning ? [h("span", { class: "progress" }, h("i", { style: `width:${pct}%` }))] : []),
  );
  resetBtn.disabled = applyBtn.disabled = !S.status.connected || busy;
  resetBtn.replaceChildren(icon("reset"), t("reset_device"));
  applyIcon.innerHTML = icons[S.dirty ? "upload" : "check"];
  applyLabel.textContent = t("apply");
}

function renderTerminal() {
  terminal.replaceChildren(
    ...(history.length ? history : [{ key: "", text: t("term_empty") }]).map((e) =>
      h("div", { class: `term-row ${e.key ? "" : "dim"}` }, h("span", { class: "term-prompt" }, "$"), h("span", { class: "term-cmd" }, e.text))),
    h("div", { class: "term-row" }, h("span", { class: "term-prompt" }, "$"), h("span", { class: "term-cursor" }, "_")),
  );
}

function chooseView(v: View) {
  S.view = v;
  try { localStorage.setItem(VIEW_KEY, v); } catch { return renderPanel(); }
  renderPanel();
}

function renderLeft() {
  menu?.destroy();
  const item = (value: View, key: string) => ({ value, label: t(key), icon: icons[value] });
  const deviceItems = [item("buttons", "tab_buttons"), item("lighting", "tab_lighting")];
  if (activeSpec().has_dock_screen) {
    deviceItems.push(item("dock", "tab_dock"));
  }
  menu = createBranchedMenu({
    items: [
      { label: t("menu_device"), children: deviceItems },
      { label: t("menu_tuning"), children: [item("performance", "tab_performance"), item("power", "tab_power")] },
      { label: t("menu_system"), children: [item("profiles", "tab_profiles"), item("advanced", "tab_advanced")] },
    ],
    defaultOpen: [0, 1, 2],
    defaultActive: S.view,
    onSelect: (value) => chooseView(value as View),
    color: "#ededed",
    accentColor: "#5ee7ff",
    lineColor: "#34343a",
    width: 260,
    rowHeight: 30,
    indent: 40,
    trunk: 14,
    radius: 0,
    lineWidth: 1.5,
    fontSize: 14,
    drawDuration: 400,
    foldDuration: 300,
  });
  colLeft.replaceChildren(
    panel(t("menu_title"), null, menu.el),
    panel(t("terminal"), t("last_used"), termBox),
  );
  renderTerminal();
}

function renderPanel() {
  const scrollTop = colMid.scrollTop;
  const views: Record<View, () => HTMLElement> = {
    buttons: () => h("div", { class: "buttons-view" }, viewMouse(), panel(null, null, viewButtons())),
    lighting: viewLighting, dock: viewDock, performance: viewPerformance, power: viewPower, profiles: viewProfiles, advanced: viewAdvanced,
  };
  const banner = permissionBanner();
  colMid.replaceChildren(...(banner ? [banner] : []), views[S.view](), viewDpi());
  colMid.scrollTop = shownView === S.view ? scrollTop : 0;
  shownView = S.view;
  renderTerminal();
}

const bentoPanel = (className: string, ...body: (Node | null | false)[]) =>
  h("section", { class: `panel magic-bento ${className}` }, ...body, h("span", { class: "magic-bento__border", "aria-hidden": "true" }));

const panel = (title: string | null, hint: string | null, ...body: (Node | null | false)[]) =>
  bentoPanel("",
    title ? h("div", { class: "panel-head" }, h("h2", {}, title), hint ? h("span", { class: "hint" }, hint) : null) : null,
    ...body);
const card = (title: string | null, ...body: (Node | null | false)[]) => panel(title, null, ...body);

function permissionBanner() {
  if (!S.status.needs_permission) return null;
  const cmd = "sudo cp packaging/linux/70-x6-control.rules /etc/udev/rules.d/ && sudo udevadm control --reload && sudo udevadm trigger";
  return bentoPanel("banner",
    icon("shield", "ico big"),
    h("div", { class: "banner-body" },
      h("h3", {}, t("perm_title")),
      h("p", {}, t("perm_body")),
      h("details", {}, h("summary", {}, t("perm_manual")), h("code", {}, cmd)),
    ),
    h("button", {
      class: "primary",
      onclick: async (e: Event) => {
        const b = e.currentTarget as HTMLButtonElement;
        b.disabled = true;
        try { await api.fixPermissions(); toast(t("perm_ok")); logCmd("perm", "udev rule --install"); }
        catch (err) { toast(String(err), "err"); }
        finally { b.disabled = false; }
      },
    }, t("perm_btn")),
  );
}

function viewDpi() {
  const spec = activeSpec();
  const d = S.profile.dpi;
  const cur = d.stages[d.current];
  const readout = h("span", { class: "big" }, String(cur.dpi));
  const rows = d.stages.map((st, i) => {
    const label = `DPI · ${t("stage")} ${i + 1}`;
    const update = (rawValue: number) => {
      const value = clampDpi(rawValue, spec);
      st.dpi = value;
      num.value = String(value);
      if (i === d.current) readout.textContent = String(value);
      changed(false, `dpi${i}`, `dpi stage ${i + 1} = ${value}`);
    };
    const num = h("input", {
      type: "number", min: spec.dpi_min, max: spec.dpi_max, step: spec.dpi_step_low, value: st.dpi, class: "dpi-num", "aria-label": label,
      onchange: (e: Event) => {
        const el = e.target as HTMLInputElement;
        const v = clampDpi(Number(el.value), spec);
        r.setValue(v);
        update(v);
      },
    });
    const r = range({ min: spec.dpi_min, max: spec.dpi_max, step: spec.dpi_step_low, value: clampDpi(st.dpi, spec), disabled: !st.enabled,
      label, format: (v) => `${clampDpi(v, spec)} DPI`, bars: 24 }, update);
    return h("div", { class: `stage-row ${st.enabled ? "" : "disabled"} ${d.current === i ? "current" : ""}` },
      h("button", { class: "stage-name", disabled: !st.enabled, title: t("active_stage"),
        onclick: () => { d.current = i; changed(true, "current", `dpi active = ${i + 1}`); renderTitlebar(); } }, `${t("stage")} ${i + 1}`),
      num, r.element,
      h("label", { class: "stage-color", title: t("dpi_color") },
        icon("lighting"),
        h("input", { type: "color", value: rgbToHex(st.color), "aria-label": `${t("dpi_color")} · ${label}`,
          oninput: (e: Event) => { st.color = hexToRgb((e.target as HTMLInputElement).value); changed(false, `color${i}`, `dpi stage ${i + 1} color ${rgbToHex(st.color)}`); },
          onchange: () => renderAll() })),
      h("label", { class: "switch sm" },
        h("input", { type: "checkbox", role: "switch", checked: st.enabled, "aria-label": label,
          "data-dpi-stage": i, onchange: (event: Event) => {
            const input = event.currentTarget as HTMLInputElement;
            if (!input.checked && !d.stages.some((stage, index) => index !== i && stage.enabled)) {
              input.checked = true;
              toast(t("dpi_one_required"), "err");
              return;
            }
            const keepFocus = input.matches(":focus-visible");
            st.enabled = input.checked;
            if (!d.stages[d.current].enabled) d.current = d.stages.findIndex((stage) => stage.enabled);
            changed(true, `en${i}`, `dpi stage ${i + 1} ${st.enabled ? "on" : "off"}`);
            if (keepFocus) colMid.querySelector<HTMLInputElement>(`[data-dpi-stage="${i}"]`)?.focus({ preventScroll: true });
          },
        }), h("span", { class: "knob", "aria-hidden": "true" })),
    );
  });
  const rangeNote = `${spec.short_name} (${spec.sensor}): ${spec.dpi_min}-${spec.dpi_max} DPI`;
  return bentoPanel("dpi",
    h("div", { class: "dpi-head" },
      h("div", { class: "dpi-title" }, h("h2", {}, "DPI"), h("span", { class: "hint" }, `${t("active_stage")} · ${d.current + 1}`)),
      h("div", { class: "hero-num" }, readout, h("span", { class: "unit" }, "DPI")),
    ),
    h("div", { class: "stage-list" }, ...rows),
    h("p", { class: "note" }, `${t("dpi_hint")} (${rangeNote})`),
  );
}

function viewMouse() {
  const spec = activeSpec();
  const art = h("div", { class: "mouse-wrap", html: mouseArt(S.slot, currentColor(), spec.physical_buttons, spec.name) });
  art.addEventListener("click", (e) => {
    const z = (e.target as Element).closest("[data-slot]");
    if (z) { S.slot = Number(z.getAttribute("data-slot")); renderPanel(); }
  });
  return panel(t("tab_buttons"), t("hint_slots"), art);
}

function actionLabel(b: ButtonBinding) {
  const a = b.action;
  if (a.type === "shortcut") {
    const mods = [[1, "Ctrl"], [2, "Shift"], [4, "Alt"], [8, "Win"]].filter(([bit]) => a.modifiers & (bit as number)).map(([, n]) => n);
    return [...mods, keyName(a.key)].join(" + ");
  }
  if (a.type === "macro") return `${t("macro")}: ${b.macro_def?.name || "-"}`;
  if (a.type === "unassigned") return t("unassigned");
  const info = S.catalog.actions.find((x) => x.id === a.id);
  return info ? tAction(info.key) : `0x${a.id.toString(16)}`;
}

function actionSelect(b: ButtonBinding) {
  const cats = [...new Set(S.catalog.actions.map((a) => a.category))];
  const cur = b.action.type === "function" ? b.action.id : b.action.type === "shortcut" ? 0x10 : b.action.type === "macro" ? 0x11 : -1;
  return h("select", {
    class: "big-select",
    onchange: (e: Event) => {
      const id = Number((e.target as HTMLSelectElement).value);
      let a: ButtonAction;
      if (id === 0x10) a = { type: "shortcut", modifiers: 0, key: 0x04 };
      else if (id === 0x11) a = { type: "macro" };
      else if (id === -1) a = { type: "unassigned" };
      else a = { type: "function", id };
      b.action = a;
      if (a.type === "macro" && !b.macro_def) b.macro_def = { name: "Macro", loops: 1, repeat_mode: 0, kind: 2, events: [] };
      changed(true, `btn${S.slot}`, bindingText());
    },
  }, ...cats.map((c) => h("optgroup", { label: t(`cat_${c}`) },
    ...S.catalog.actions.filter((a) => a.category === c).map((a) =>
      h("option", { value: a.id, selected: a.id === cur, title: a.confirmed ? "" : t("unconfirmed") },
        tAction(a.key) + (a.confirmed ? "" : " *"))))),
    h("option", { value: -1, selected: cur === -1 }, t("unassigned")));
}

const bindingText = () =>
  `button ${activeSpec().physical_buttons.find((p) => p.slot === S.slot)?.number ?? S.slot + 1} = ${actionLabel(S.profile.buttons[S.slot])}`;

const keyName = (code: number) =>
  [...S.catalog.keys, ...S.catalog.mouse_codes].find((k) => k.usage === code)?.name ?? `0x${code.toString(16)}`;

function shortcutEditor(a: Extract<ButtonAction, { type: "shortcut" }>) {
  const mods: [number, string][] = [[1, "Ctrl"], [2, "Shift"], [4, "Alt"], [8, "Win"]];
  return h("div", { class: "sub" },
    h("div", { class: "row wrap" },
      ...mods.map(([bit, name]) => h("label", { class: `chip ${(a.modifiers & bit) !== 0 ? "on" : ""}` }, h("input", {
        type: "checkbox", checked: (a.modifiers & bit) !== 0,
        onchange: (e: Event) => { a.modifiers = (e.target as HTMLInputElement).checked ? a.modifiers | bit : a.modifiers & ~bit; changed(true, `btn${S.slot}`, bindingText()); },
      }), name)),
      h("select", { onchange: (e: Event) => { a.key = Number((e.target as HTMLSelectElement).value); changed(true, `btn${S.slot}`, bindingText()); } },
        ...S.catalog.keys.map((k) => h("option", { value: k.usage, selected: k.usage === a.key }, k.name))),
    ),
    h("input", {
      class: "capture", readOnly: true, placeholder: t("press_key"),
      onkeydown: (e: KeyboardEvent) => {
        e.preventDefault();
        const k = codeToHid(e.code);
        if (k === undefined || k >= 0xe0) return;
        a.key = k; a.modifiers = modifierBits(e); changed(true, `btn${S.slot}`, bindingText());
      },
    }),
  );
}

function macroEditor(m: Macro) {
  let recording = false;
  let last = 0;
  const list = h("div", { class: "macro-list" });
  const renderList = () => list.replaceChildren(
    ...(m.events.length ? m.events.map((ev, i) => h("div", { class: "macro-row" },
      h("span", { class: `tag ${ev.down ? "down" : "up"}` }, ev.down ? "↓" : "↑"),
      h("span", { class: "key" }, keyName(ev.code)),
      h("input", { type: "number", min: 1, max: 60000, value: ev.delay_ms,
        onchange: (e: Event) => { ev.delay_ms = Math.max(1, Number((e.target as HTMLInputElement).value)); changed(); } }),
      h("span", { class: "muted" }, t("delay")),
      h("button", { class: "icon-btn", onclick: () => { m.events.splice(i, 1); changed(); renderList(); } }, icon("close")),
    )) : [h("p", { class: "note center" }, t("macro_empty"))]),
  );
  renderList();

  const recBtn = h("button", { class: "ghost" }, icon("record"), t("record"));
  const onKey = (e: KeyboardEvent) => {
    if (!recording) return;
    e.preventDefault();
    const code = codeToHid(e.code);
    if (code === undefined || (e.type === "keydown" && e.repeat)) return;
    const now = performance.now();
    if (m.events.length) m.events[m.events.length - 1].delay_ms = Math.max(1, Math.round(now - last));
    last = now;
    m.events.push({ code, down: e.type === "keydown", delay_ms: 10 });
    changed(); renderList();
  };
  recBtn.onclick = () => {
    recording = !recording;
    recBtn.replaceChildren(icon(recording ? "stop" : "record"), recording ? t("stop") : t("record"));
    recBtn.classList.toggle("rec", recording);
    last = performance.now();
    if (recording) { window.addEventListener("keydown", onKey); window.addEventListener("keyup", onKey); }
    else { window.removeEventListener("keydown", onKey); window.removeEventListener("keyup", onKey); }
  };
  const mouseSel = h("select", {}, ...S.catalog.mouse_codes.map((k) => h("option", { value: k.usage }, k.name)));

  return h("div", { class: "sub macro" },
    h("div", { class: "row wrap" },
      h("label", { class: "field grow" }, h("span", { class: "label" }, h("span", {}, t("macro_name"))),
        h("input", { value: m.name, maxLength: 20, oninput: (e: Event) => { m.name = (e.target as HTMLInputElement).value; changed(); } })),
      h("label", { class: "field small" }, h("span", { class: "label" }, h("span", {}, t("loops"))),
        h("input", { type: "number", min: 1, max: 255, value: m.loops, disabled: m.repeat_mode !== 0,
          onchange: (e: Event) => { m.loops = Math.min(255, Math.max(1, Number((e.target as HTMLInputElement).value))); changed(); } })),
    ),
    segmented({ label: t("repeat_mode"), value: m.repeat_mode,
      options: [0, 1, 2].map((v) => ({ value: v, label: t(`rm_${v}`) })),
      onChange: (v) => { m.repeat_mode = v; changed(true); } }),
    ...(activeSpec().id === "x1" ? [h("p", { class: "note" }, t("macro_x1_note"))] : []),
    h("div", { class: "row wrap" },
      recBtn,
      mouseSel,
      h("button", { class: "ghost", onclick: () => {
        const code = Number(mouseSel.value);
        m.events.push({ code, down: true, delay_ms: 30 }, { code, down: false, delay_ms: 30 });
        changed(); renderList();
      } }, icon("plus"), t("add_mouse")),
      h("button", { class: "ghost", onclick: () => { m.events = []; changed(); renderList(); } }, icon("trash"), t("clear")),
    ),
    list,
  );
}

function viewButtons() {
  const phys = activeSpec().physical_buttons;
  const physSlots = new Set(phys.map((p) => p.slot));
  const b = S.profile.buttons[S.slot];
  const physInfo = phys.find((p) => p.slot === S.slot);
  const title = physInfo ? `${physInfo.number} · ${t(physInfo.key)}` : `${t("slot")} ${S.slot + 1}`;
  const hint = (activeSpec().id === "x1" ? SLOT_HINT_X1 : SLOT_HINT)[S.slot];
  const defaultHint = hint ? `${t("default_was")}: ${tAction(hint)}` : null;

  const row = (slot: number, num: string, label: string) => {
    const bb = S.profile.buttons[slot];
    return h("button", { class: `slot ${slot === S.slot ? "on" : ""}`, onclick: () => { S.slot = slot; renderPanel(); } },
      h("span", { class: "slot-n" }, num),
      h("span", { class: "slot-body" }, h("small", {}, label), h("span", { class: "slot-t" }, actionLabel(bb))));
  };
  const hidden = S.profile.buttons.map((_, i) => i).filter((i) => !physSlots.has(i));

  return h("div", { class: "editor" },
      h("div", { class: "editor-head" }, h("h1", {}, title.toUpperCase()), defaultHint ? h("p", { class: "note" }, defaultHint) : null),
      h("div", {},
        h("div", { class: "field" }, h("span", { class: "label" }, h("span", {}, t("action"))), actionSelect(b)),
        b.action.type === "shortcut" ? shortcutEditor(b.action) : null,
        b.action.type === "macro" && b.macro_def ? macroEditor(b.macro_def) : null,
      ),
      h("div", { class: "rule" }),
      h("div", {},
        h("div", { class: "slot-list" }, ...phys.map((p) => row(p.slot, String(p.number), t(p.key)))),
        h("div", { class: "hidden-slots" },
          toggle(t("show_hidden"), S.showHidden, (v) => { S.showHidden = v; if (!v && !physSlots.has(S.slot)) S.slot = phys[0]?.slot ?? 0; renderPanel(); }),
          S.showHidden ? [h("p", { class: "note warn" }, t("hidden_note")),
            h("div", { class: "slot-list dim" }, ...hidden.map((i) => row(i, String(i + 1), `${t("slot")} ${i + 1}`)))] : null,
        ),
      ),
  );
}

function viewDock() {
  const spec = activeSpec();
  const w = spec.dock_screen_width || 128;
  const hPx = spec.dock_screen_height || 128;
  const slots = spec.dock_screen_slots || 5;
  const ready = S.status.dock_connected || api.isMock;
  const busy = S.status.busy;

  const fileInput = h("input", {
    type: "file",
    accept: "image/*",
    style: "display:none",
    onchange: (e: Event) => {
      const file = (e.target as HTMLInputElement).files?.[0];
      if (!file) return;
      const url = URL.createObjectURL(file);
      const img = new Image();
      img.onload = () => {
        const canvas = document.createElement("canvas");
        canvas.width = w;
        canvas.height = hPx;
        const ctx = canvas.getContext("2d")!;
        ctx.fillStyle = "#000000";
        ctx.fillRect(0, 0, w, hPx);
        const scale = Math.max(w / img.width, hPx / img.height);
        const dw = img.width * scale;
        const dh = img.height * scale;
        ctx.drawImage(img, (w - dw) / 2, (hPx - dh) / 2, dw, dh);
        const data = ctx.getImageData(0, 0, w, hPx).data;
        S.dockRgba = Array.from(data);
        S.dockPreview = canvas.toDataURL("image/png");
        URL.revokeObjectURL(url);
        renderPanel();
      };
      img.onerror = () => {
        URL.revokeObjectURL(url);
        toast("invalid image", "err");
      };
      img.src = url;
    },
  }) as HTMLInputElement;

  const slotOpts = Array.from({ length: slots }, (_, i) => ({
    value: i,
    label: `${i + 1}`,
  }));

  return h("div", { class: "dock-view" },
    panel(t("dock_title"), `${w}x${hPx} RGB565`,
      h("div", { class: "dock-status" },
        h("i", { class: `mark ${ready ? "ok" : "warn"}` }),
        h("span", {}, ready ? t("dock_connected") : t("dock_disconnected")),
      ),
      h("div", { class: "rule" }),
      h("div", { class: "dock-section" },
        h("div", { class: "dock-section-info" },
          h("strong", {}, t("dock_clock_title")),
          h("p", { class: "note" }, t("dock_clock_note")),
        ),
        h("button", {
          type: "button",
          class: "primary",
          disabled: !ready || busy,
          onclick: async () => {
            const now = new Date();
            try {
              await api.syncDockClock(
                now.getFullYear(),
                now.getMonth() + 1,
                now.getDate(),
                now.getHours(),
                now.getMinutes(),
                now.getSeconds(),
              );
              logCmd("dock_clock", `dock clock --sync ${now.toTimeString().slice(0, 8)}`);
              toast(t("dock_clock_ok"));
            } catch (err) {
              toast(String(err), "err");
            }
          },
        }, t("dock_clock_btn")),
      ),
      h("div", { class: "rule" }),
      h("div", { class: "dock-img-grid" },
        h("div", { class: "dock-preview-box", style: `width:${w}px;height:${hPx}px` },
          S.dockPreview
            ? h("img", { src: S.dockPreview, width: w, height: hPx, alt: "dock preview" })
            : h("span", { class: "note" }, `${w}x${hPx}`),
        ),
        h("div", { class: "dock-img-controls" },
          h("strong", {}, t("dock_img_title")),
          h("p", { class: "note" }, t("dock_img_note")),
          segmented({
            label: t("dock_slot"),
            options: slotOpts,
            value: S.dockSlot,
            onChange: (v: number) => { S.dockSlot = v; renderPanel(); },
          }),
          h("div", { class: "dock-actions" },
            fileInput,
            h("button", { type: "button", class: "ghost", disabled: busy, onclick: () => fileInput.click() }, icon("upload"), t("dock_pick_btn")),
            h("button", {
              type: "button",
              class: "primary",
              disabled: !ready || busy || !S.dockRgba,
              onclick: async () => {
                if (!S.dockRgba) {
                  toast(t("dock_no_image"), "err");
                  return;
                }
                try {
                  const chunks = await api.uploadDockImage(S.dockSlot, S.dockRgba);
                  logCmd("dock_img", `dock image --slot ${S.dockSlot + 1} --chunks ${chunks}`);
                  toast(t("dock_upload_ok"));
                } catch (err) {
                  toast(String(err), "err");
                }
              },
            }, icon("check"), t("dock_upload_btn")),
          ),
        ),
      ),
    ),
  );
}

function viewLighting() {
  const l = S.profile.lighting;
  const isStatic = STATIC_MODES.includes(l.mode);
  return panel(t("led_title"), tLight(S.catalog.light_modes[l.mode] ?? ""),
      h("div", { class: "modes", style: `--c:${rgbToHex(l.color)}` },
        ...S.catalog.light_modes.map((k, i) => h("button", {
          class: `mode ${l.mode === i ? "on" : ""}`, title: tLight(k),
          onclick: () => { l.mode = i; changed(true, "led", `led mode = ${k}`); },
        }, tLight(k)))),
      h("div", { class: "grid1" },
        slider({ label: t("brightness"), min: 1, max: 8, value: l.brightness, disabled: !isStatic, note: t("brightness_note"),
          onInput: (v) => { l.brightness = v; changed(false, "bright", `led brightness = ${v}`); } }),
        slider({ label: t("speed"), min: 4, max: 8, value: Math.min(8, Math.max(4, l.speed)),
          onInput: (v) => { l.speed = v; changed(false, "speed", `led speed = ${v}`); } }),
        h("label", { class: "field" }, h("span", { class: "label" }, h("span", {}, t("color"))),
          h("span", { class: "color-big", style: `--c:${rgbToHex(l.color)}` },
            h("input", { type: "color", value: rgbToHex(l.color),
              oninput: (e: Event) => { l.color = hexToRgb((e.target as HTMLInputElement).value); changed(false, "ledcolor", `led color ${rgbToHex(l.color)}`); },
              onchange: () => renderPanel() }))),
        h("label", { class: "field" }, h("span", { class: "label" }, h("span", {}, t("ble_mode"))),
          h("select", { onchange: (e: Event) => { S.profile.ble_light_mode = Number((e.target as HTMLSelectElement).value); changed(false, "bleled", `led ble mode = ${S.catalog.light_modes[S.profile.ble_light_mode]}`); } },
            ...S.catalog.light_modes.slice(0, 6).map((k, i) => h("option", { value: i, selected: i === S.profile.ble_light_mode }, tLight(k))))),
      ),
      h("p", { class: "note" }, t("led_note")),
  );
}

function viewPerformance() {
  const spec = activeSpec();
  const s = S.profile.sensor;
  const rates: PollingRate[] = spec.max_polling_hz >= 8000
    ? ["hz125", "hz250", "hz500", "hz1000", "hz2000", "hz4000", "hz8000"]
    : ["hz125", "hz250", "hz500", "hz1000"];
  const main = panel(t("tab_performance"), spec.sensor,
      segmented<PollingRate>({ label: t("polling"),
        value: S.profile.polling,
        options: rates.map((p) => ({ value: p, label: t(p), sub: t(`${p}_d`) })),
        onChange: (p) => { S.profile.polling = p; changed(false, "poll", `polling = ${t(p)}`); },
      }),
      h("div", { class: "toggles" },
        spec.has_motion_sync ? toggle(t("motion_sync"), s.motion_sync, (v) => { s.motion_sync = v; changed(false, "msync", `motion-sync ${v ? "on" : "off"}`); }) : null,
        toggle(t("ripple"), s.ripple_control, (v) => { s.ripple_control = v; changed(false, "ripple", `ripple ${v ? "on" : "off"}`); }),
        toggle(t("angle_snap"), s.angle_snap, (v) => { s.angle_snap = v; changed(false, "snap", `angle-snap ${v ? "on" : "off"}`); }),
      ),
      h("div", { class: spec.has_lod ? "grid2" : "grid1" },
        slider({ label: t("debounce"), min: 0, max: 25, value: s.debounce, format: (v) => `${v * 2} ms${v === 0 ? ` (${t("off")})` : ""}`,
          onInput: (v) => { s.debounce = v; changed(false, "deb", `debounce = ${v * 2} ms`); } }),
        spec.has_lod ? segmented({ label: t("lod"), note: t("lod_note"), value: s.lift_off,
          options: [{ value: 0, label: "1 mm" }, { value: 1, label: "2 mm" }], onChange: (v) => { s.lift_off = v; changed(false, "lod", `lod = ${v + 1} mm`); } }) : null,
      ),
      h("p", { class: "note" }, t("debounce_note")),
  );
  return h("div", { class: "stack" }, main, reportTimingPanel());
}

function timingUsLabel(value: number) {
  if (value >= 1000) return `${(value / 1000).toFixed(2)} ms`;
  return `${Math.round(value)} µs`;
}

function reportTimingResultBlock(result: ReportTiming) {
  const s = result.interval_us;
  const max = Math.max(1, ...result.histogram);
  const cell = (label: string, value: string) =>
    h("div", { class: "timing-cell" }, h("span", { class: "timing-label" }, label), h("strong", {}, value));
  const bars = result.histogram.map((v, i) => {
    const label = i === result.histogram.length - 1 ? "≥ 3 ms" : `${i * 50}–${(i + 1) * 50} µs`;
    return h("i", { class: v ? "on" : "", style: v ? `height:${Math.max(2, (v / max) * 100)}%` : "height:0", title: `${label}: ${v}` });
  });
  return h("div", { class: "timing-result" },
    result.warning ? h("p", { class: "note warn" }, t("timing_few")) : null,
    h("div", { class: "timing-grid" },
      cell(t("timing_duration"), `${(result.duration_ms / 1000).toFixed(0)} s`),
      cell(t("timing_reports"), String(result.reports)),
      cell(t("timing_hz"), `${result.average_hz.toFixed(1)} Hz`),
      cell(t("timing_gaps1"), String(result.gaps_gt_1ms)),
      cell(t("timing_gaps2"), String(result.gaps_gt_2ms)),
      cell(t("timing_gaps5"), String(result.gaps_gt_5ms)),
      cell(t("timing_gaps8"), String(result.gaps_gt_8ms)),
      cell(t("timing_gaps10"), String(result.gaps_gt_10ms)),
      cell(t("timing_gaps16"), String(result.gaps_gt_16ms)),
      cell(t("timing_min"), timingUsLabel(s.min)),
      cell(t("timing_median"), timingUsLabel(s.median)),
      cell(t("timing_p95"), timingUsLabel(s.p95)),
      cell(t("timing_p99"), timingUsLabel(s.p99)),
      cell(t("timing_p99_9"), timingUsLabel(s.p99_9)),
      cell(t("timing_max"), timingUsLabel(s.max)),
      cell(t("timing_mean"), timingUsLabel(s.mean)),
      cell(t("timing_stdev"), timingUsLabel(s.stdev)),
      cell(t("timing_foreground"), `${Math.round(result.foreground_ratio * 100)}%`),
    ),
    h("div", { class: "hist" }, ...bars),
    h("p", { class: "note" }, t("timing_hist")),
    result.device_name ? h("p", { class: "note" }, `${t("timing_device")}: ${result.device_name}`) : null,
    result.log_path ? h("p", { class: "note" }, `${t("timing_log")}: ${result.log_path}`) : null,
    result.detail_path ? h("p", { class: "note" }, `${t("timing_detail")}: ${result.detail_path}`) : null,
  );
}

function reportTimingPanel() {
  const supported = S.catalog.platform === "windows";
  const running = S.reportTimingRunning;
  const p = S.timingProgress;
  const statusText = running
    ? `${t("timing_running")} · ${p.reports} ${t("timing_progress")} · ${(p.elapsed_ms / 1000).toFixed(1)} s`
    : S.timingError ? `${t("timing_error")}: ${S.timingError}` : "";
  const button = h("button", {
    type: "button", class: "primary", disabled: !supported || running || S.status.busy,
    onclick: () => runReportTiming(),
  }, icon("performance"), running ? t("timing_running") : t("timing_run"));
  const body: (Node | null | false)[] = [
    h("p", { class: "note" }, t("timing_note")),
    supported ? null : h("p", { class: "note warn" }, t("timing_windows_only")),
    h("p", { class: "note" }, t("timing_keep_moving")),
    h("div", { class: "row wrap" }, button),
    h("p", { id: "timing-status", class: `note ${S.timingError && !running ? "warn" : ""}` }, statusText),
  ];
  if (S.timingResult) body.push(reportTimingResultBlock(S.timingResult));
  return panel(t("timing_title"), t("timing_hint"), ...body);
}

async function runReportTiming() {
  if (S.reportTimingRunning || S.status.busy) return;
  S.reportTimingRunning = true;
  S.timingError = null;
  S.timingResult = null;
  S.timingProgress = { reports: 0, elapsed_ms: 0 };
  renderFab();
  renderPanel();
  try {
    S.timingResult = await api.measureReportTiming(10000);
  } catch (e) {
    S.timingError = String(e);
    toast(S.timingError, "err");
  } finally {
    S.reportTimingRunning = false;
    renderFab();
    renderPanel();
  }
}

function viewPower() {
  const p = S.profile.power;
  return panel(t("tab_power"), null,
    h("div", { class: "grid2" },
      slider({ label: t("sleep"), min: 1, max: 60, value: p.sleep_half_minutes, format: (v) => `${(v * 0.5).toFixed(1)} ${t("minutes")}`,
        onInput: (v) => { p.sleep_half_minutes = v; changed(false, "sleep", `sleep = ${(v * 0.5).toFixed(1)} min`); } }),
      slider({ label: t("deep_sleep"), min: 1, max: 60, value: p.deep_sleep_minutes, format: (v) => `${v} ${t("minutes")}`,
        onInput: (v) => { p.deep_sleep_minutes = v; changed(false, "deep", `deep-sleep = ${v} min`); } }),
    ),
    h("p", { class: "note" }, t("sleep_note")));
}

async function reloadStore() {
  S.store = await api.store();
  S.profile = structuredClone(S.store.profiles.find((p) => p.id === S.store.active)!.profile);
  syncProfileToModel(activeSpec());
  renderAll();
}

function viewProfiles() {
  const fileInput = h("input", {
    type: "file", accept: ".json,application/json", style: "display:none",
    onchange: async (e: Event) => {
      const f = (e.target as HTMLInputElement).files?.[0];
      if (!f) return;
      try {
        const prof = JSON.parse(await f.text()) as Profile;
        const id = await api.createProfile(prof.name || f.name.replace(/\.json$/, ""), prof);
        await api.setActive(id); S.dirty = true; await reloadStore();
      } catch (err) { toast(String(err), "err"); }
    },
  });
  const exportProfile = () => {
    const blob = new Blob([JSON.stringify(S.profile, null, 2)], { type: "application/json" });
    const a = h("a", { href: URL.createObjectURL(blob), download: `${S.profile.name || "profile"}.json` });
    a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  };
  const tool = (ic: string, label: string, fn: () => void, cls = "ghost") => h("button", { class: cls, onclick: fn }, icon(ic), label);
  return h("div", { class: "stack" },
    card(t("profiles"),
      h("div", { class: "profiles" }, ...S.store.profiles.map((e) => h("button", {
        class: `profile ${e.id === S.store.active ? "on" : ""}`,
        onclick: async () => { if (e.id !== S.store.active) { await api.setActive(e.id); S.dirty = true; logCmd("profile", `profile use "${e.profile.name}"`); await reloadStore(); } },
      }, h("span", { class: "dots" }, ...e.profile.dpi.stages.filter((s) => s.enabled).map((s) => h("i", { style: `background:${rgbToHex(s.color)}` }))),
        h("strong", {}, e.profile.name), h("small", {}, `${e.profile.dpi.stages[e.profile.dpi.current].dpi} DPI · ${t(e.profile.polling)}`),
        h("span", { class: "radio" })))),
      h("div", { class: "row wrap" },
        tool("plus", t("new_profile"), async () => { const id = await api.createProfile(`${t("profiles")} ${S.store.profiles.length + 1}`); await api.setActive(id); S.dirty = true; await reloadStore(); }),
        tool("copy", t("duplicate"), async () => { const id = await api.createProfile(`${S.profile.name} (2)`, S.profile); await api.setActive(id); await reloadStore(); }),
        tool("edit", t("rename"), async () => { const n = prompt(t("rename"), S.profile.name); if (n) { S.profile.name = n; await api.saveProfile(S.store.active, S.profile); await reloadStore(); } }),
        tool("upload", t("import"), () => fileInput.click()),
        tool("download", t("export"), exportProfile),
        tool("trash", t("delete"), async () => { try { await api.deleteProfile(S.store.active); await reloadStore(); } catch (e) { toast(String(e), "err"); } }, "ghost danger"),
        fileInput,
      )),
  );
}

function viewAdvanced() {
  const pre = h("div", { class: "packets" }, "...");
  api.preview(S.profile).then((rows) => pre.replaceChildren(
    ...rows.map(([name, hex]) => h("div", {}, h("strong", {}, name), h("code", {}, hex)))));
  const usb = S.status.link === "wired" || S.status.link === "dongle";
  const modelSelect = h("select", {
    id: "advanced-model-select",
    name: "model",
    "aria-describedby": "advanced-model-note",
    onchange: async (e: Event) => {
      const next = (e.target as HTMLSelectElement).value as MouseModel;
      S.status = await api.setModel(next);
      syncProfileToModel(activeSpec());
      logCmd("model", `model set ${next}`);
      renderAll();
    },
  }, ...S.catalog.models.map((m) =>
    h("option", { value: m.id, selected: m.id === S.status.model }, `${m.name} (${m.sensor})`)));
  return card(t("tab_advanced"),
      h("div", { class: "field" },
        h("label", { class: "label", for: "advanced-model-select" }, h("span", {}, t("model_override_label"))),
        modelSelect,
        h("p", { id: "advanced-model-note", class: "note" }, t("model_override_note")),
      ),
      h("div", { class: "rule" }),
      h("p", { class: "note warn" }, t("read_warn")),
      h("button", { type: "button", class: "ghost", disabled: !usb || S.status.busy, onclick: async () => {
        if (!confirm(t("read_warn"))) return;
        try { await api.readFromDevice(); S.dirty = false; logCmd("read", "device read --all"); await reloadStore(); toast(t("read_ok")); }
        catch (e) { toast(String(e), "err"); }
      } }, icon("read"), t("read_btn")),
      h("button", { type: "button", class: "ghost", title: t("apply_all_note"), disabled: !S.status.connected || S.status.busy, onclick: () => apply(true) }, icon("upload"), t("apply_all")),
      h("details", { class: "packets-box" }, h("summary", {}, t("packets")), h("p", { class: "note" }, t("packets_note")), pre),
  );
}

async function apply(full: boolean) {
  try {
    clearTimeout(saveTimer);
    await api.saveProfile(S.store.active, S.profile);
    const n = await api.apply(S.store.active, full);
    S.dirty = false; S.progress = null;
    logCmd(`apply${Date.now()}`, `apply${full ? " --all" : ""} -> ${n} reports`);
    renderFab();
    toast(n === 0 ? t("up_to_date") : `${t("applied")} · ${n}`);
  } catch (e) {
    S.progress = null; renderFab(); toast(String(e), "err");
  }
}

async function boot() {
  const fibers = h("div", { class: "bg-fibers" });
  document.body.prepend(fibers);
  mountGhostFibers(fibers, {
    glowColor: "#c8c8c8", lineColor: "#b0b0b0", secondaryColor: "#ababab",
    layers: 3, twist: 1.2, threads: 72, fiberStyle: "dots", depthOfField: 0.85,
    hoverEffect: "focus", intro: true, mouseInteraction: true, brightness: 0.8, dpr: 1,
  });
  mountLetterGlitch(termFx, {
    glitchColors: ["#ffffff", "#5ee7ff"], baseOpacity: 0.1, fontSize: 12, glitchAmount: 0.3,
    flow: 0.5, clickEffect: "tear", cursorRadius: 90, edgeFade: 0.08, dpr: 1,
  });
  [S.catalog, S.status] = await Promise.all([api.catalog(), api.status()]);
  await reloadStore();
  await on<Status>("device-status", (st) => {
    const modelChanged = st.model !== S.status.model;
    const permChanged = st.needs_permission !== S.status.needs_permission || st.connected !== S.status.connected;
    if (st.connected !== S.status.connected) logCmd(`link${Date.now()}`, st.connected ? `connect ${st.link}` : "disconnect");
    if (modelChanged) logCmd(`model${Date.now()}`, `model detected ${st.model}`);
    S.status = st;
    if (modelChanged) syncProfileToModel(activeSpec());
    renderTitlebar();
    renderFab();
    if (permChanged || modelChanged) renderPanel();
  });
  await on<{ done: number; total: number }>("apply-progress", (p) => { S.progress = p; renderFab(); });
  await on<ReportTimingProgress>("report-timing-progress", (p) => {
    S.timingProgress = p;
    const el = document.getElementById("timing-status");
    if (el && S.reportTimingRunning) {
      el.textContent = `${t("timing_running")} · ${p.reports} ${t("timing_progress")} · ${(p.elapsed_ms / 1000).toFixed(1)} s`;
    }
  });
  window.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === "s") { e.preventDefault(); if (S.status.connected) apply(false); }
  });
}

boot().catch((e) => { root.textContent = String(e); });
