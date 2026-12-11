# OpenMouse HUB - Frontend

Vite + TypeScript frontend for OpenMouse HUB.

## Structure

- `index.html`: App entry document titled **OpenMouse HUB**.
- `src/types.ts`: TypeScript mirrors of the Rust `x6-protocol` and `src-tauri` types (`MouseModel`, `ModelSpec`, `Profile`, `Status`, `Catalog`).
- `src/api.ts`: Thin IPC wrapper over Tauri `invoke` / `listen`, falling back to `src/mock.ts` when running in a browser (`npm run dev`).
- `src/main.ts`: Main UI shell with read-only titlebar detected-model badge (`Detected: <model>`), live connection/battery/DPI status, dynamic per-model DPI stage editor (clamping to sensor step and max DPI), physical button layout, macro editor, lighting, charging dock screen view (clock sync and 128x128 RGB565 image upload for models with a dock screen), sensor performance controls, power timers, profiles, and Advanced panel (manual model override selector, device read, full resend, and HID report preview).
- `src/icons.ts`: Inline SVG icon set and dynamic mouse hotspot renderer (`mouseArt`) filtered by the active model's physical buttons.
- `src/i18n.ts`: Spanish (`es`) and English (`en`) UI translations.
- `src/mock.ts` and `src/mock-catalog.json`: Browser preview backend generated from `x6ctl catalog`.
- `src/styles.css` and `src/fx/`: Dark theme styles and interactive visual effects.

## Commands

```sh
npm run dev
npm run build
```
