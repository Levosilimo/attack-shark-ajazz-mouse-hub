import type { PhysicalButton } from "./types";

const svg = (body: string) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;

export const icons: Record<string, string> = {
  dpi: svg('<circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3"/>'),
  buttons: svg('<rect x="6" y="2.5" width="12" height="19" rx="6"/><path d="M12 2.5v6M6 8.5h12"/>'),
  lighting: svg('<path d="M9 18h6M10 21h4"/><path d="M12 3a6 6 0 0 0-3.6 10.8c.6.5 1 1.2 1 2V16h5.2v-.2c0-.8.4-1.5 1-2A6 6 0 0 0 12 3z"/>'),
  dock: svg('<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M7 20h10M9 16v4M15 16v4"/>'),
  performance: svg('<path d="M4 15a8 8 0 1 1 16 0"/><path d="M12 15l4-5"/><circle cx="12" cy="15" r="1.2"/>'),
  power: svg('<rect x="3" y="7" width="16" height="10" rx="3"/><path d="M22 11v2"/><path d="M10 9l-2 3h4l-2 3"/>'),
  profiles: svg('<rect x="4" y="4" width="16" height="16" rx="4"/><path d="M8 9h8M8 13h8M8 17h5"/>'),
  advanced: svg('<path d="M8 8l-4 4 4 4M16 8l4 4-4 4M13.5 5l-3 14"/>'),
  close: svg('<path d="M6 6l12 12M18 6L6 18"/>'),
  minimize: svg('<path d="M6 12h12"/>'),
  maximize: svg('<rect x="6" y="6" width="12" height="12" rx="2"/>'),
  wired: svg('<path d="M12 3v6M9 9h6v4a3 3 0 0 1-6 0V9zM12 16v5"/>'),
  dongle: svg('<rect x="8" y="9" width="8" height="12" rx="2"/><path d="M10 9V5h4v4M8.5 3.5a5 5 0 0 1 7 0"/>'),
  ble: svg('<path d="M7 7l10 10-5 4V3l5 4L7 17"/>'),
  search: svg('<circle cx="11" cy="11" r="6"/><path d="M20 20l-4.5-4.5"/>'),
  shield: svg('<path d="M12 3l8 3v6c0 4.5-3.4 8.2-8 9-4.6-.8-8-4.5-8-9V6l8-3z"/><path d="M9 12l2 2 4-4"/>'),
  plus: svg('<path d="M12 5v14M5 12h14"/>'),
  trash: svg('<path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"/>'),
  copy: svg('<rect x="8" y="8" width="12" height="12" rx="3"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>'),
  edit: svg('<path d="M4 20h4L19 9l-4-4L4 16v4z"/>'),
  upload: svg('<path d="M12 16V4M7 9l5-5 5 5M5 20h14"/>'),
  download: svg('<path d="M12 4v12M7 11l5 5 5-5M5 20h14"/>'),
  reset: svg('<path d="M4 12a8 8 0 1 0 2.4-5.7L4 8.5"/><path d="M4 4v4.5h4.5"/>'),
  record: svg('<circle cx="12" cy="12" r="6" fill="currentColor"/>'),
  stop: svg('<rect x="7" y="7" width="10" height="10" rx="2" fill="currentColor"/>'),
  read: svg('<path d="M12 3v12M7 10l5 5 5-5"/><rect x="4" y="17" width="16" height="4" rx="2"/>'),
  check: svg('<path d="M5 12l5 5 9-10"/>'),
};

import mousePhoto from "./assets/x6-mouse.png";

export const logoSvg = `<svg viewBox="0 0 32 32" aria-hidden="true">
  <rect width="32" height="32" fill="#0b0b0d"/>
  <path d="M12 5h8l3 3v15l-4 4h-6l-4-4V8z" fill="#ececee"/>
  <path d="M15.5 5h1v8.5h-1zM9 13h14v1H9z" fill="#0b0b0d"/>
  <path d="M14.5 16.5h3v3h-3z" fill="var(--logo-led, #5ee7ff)"/>
</svg>`;

const SLOT_COORDS: Record<number, { zone: [number, number, number, number]; badge: [number, number] }> = {
  0: { zone: [17, 10, 28, 35], badge: [30, 28] },
  1: { zone: [55, 10, 28, 35], badge: [70, 28] },
  2: { zone: [44, 14, 12, 16], badge: [50, 5] },
  3: { zone: [46, 37.5, 8, 8], badge: [62, 41.5] },
  4: { zone: [46, 37.5, 8, 6.5], badge: [62, 40.5] },
  5: { zone: [46, 45, 8, 6.5], badge: [62, 48] },
  6: { zone: [11, 35, 6, 13], badge: [3, 41] },
  7: { zone: [11, 49, 6, 13], badge: [3, 55] },
};

export const mouseArt = (
  sel: number | null,
  ledColor = "#5ee7ff",
  buttons: PhysicalButton[] = [],
  modelName = "Attack Shark",
) => {
  const zones = buttons
    .map((b) => ({ b, c: b.key === "btn_side_front" ? SLOT_COORDS[6] : b.key === "btn_side_rear" ? SLOT_COORDS[7] : b.key === "btn_mode" ? SLOT_COORDS[4] : SLOT_COORDS[b.slot] }))
    .filter((z) => z.c)
    .map((z) => ({ slot: z.b.slot, n: z.b.number, ...z.c }));
  return `
<div class="mouse-art">
  <img src="${mousePhoto}" alt="${modelName}" draggable="false"/>
  <i class="led" style="--led:${ledColor}"></i>
  ${zones.map((z) => `<span class="zone ${sel === z.slot ? "on" : ""}" data-slot="${z.slot}" style="left:${z.zone[0]}%;top:${z.zone[1]}%;width:${z.zone[2]}%;height:${z.zone[3]}%"></span>`).join("")}
  ${zones.map((z) => `<span class="badge ${sel === z.slot ? "on" : ""}" data-slot="${z.slot}" style="left:${z.badge[0]}%;top:${z.badge[1]}%">${z.n}</span>`).join("")}
</div>`;
};
