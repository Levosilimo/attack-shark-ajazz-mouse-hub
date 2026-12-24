# X6 Control - Complete technical documentation

This document describes the Attack Shark X6 mouse protocol and the architecture of X6 Control. It records the evidence needed to continue development without repeating the original reverse engineering.

Evidence labels

- **[OBS]** observed directly in the original binary (given address);
- **[INF]** inferred from indirect evidence;
- **[?]** unknown or unconfirmed.

Addresses such as `0x41xxxx` refer to the original executable after reversing the Inno Setup filter (§10). Its SHA-256 is listed in §10.

---

## Index

1. [Quick summary](#1-quick-summary)
2. [USB/HID Identification](#2-usbhid-identification)
3. [Report transport](#3-report-transport)
4. [Common format of configuration reports](#4-common-format-of-configuration-reports)
5. [Configuration reports, byte by byte](#5-configuration-reports-byte-by-byte)
6. [Button function table](#6-button-function-table)
7. [Status events (input report 0x03)](#7-status-events-input-report-0x03)
8. [Factory values and ranges](#8-factory-values-and-ranges)
9. [Architecture of this application](#9-architecture-of-this-application)
10. [Protocol analysis (reproducible without REA)](#10-protocol-analysis-reproducible-without-rea)
11. [Original software map (reference)](#11-original-software-map-reference)
12. [Unknowns and pending work](#12-unknowns-and-pending-work)
13. [How to verify or discover more without REA](#13-how-to-verify-or-discover-more-without-rea)
14. [Bluetooth LE](#14-bluetooth-le-obs-sub_405880)
15. [Reading configuration (experimental)](#15-reading-configuration-experimental)
16. [Security: blocked reports](#16-security-blocked-reports)
17. [Open-source references](#17-open-source-references)
18. [Report delivery timing test](#18-report-delivery-timing-test)

---

## 1. Quick summary

| Concept | Value |
|---|---|
| Vendor ID | `0x1D57` |
| PID receiver 2.4 GHz | `0xFA60` |
| PID wired mouse | `0xFA61` |
| BLE (original detection) | VID `0x045E`, PID `0x0040` |
| Configuration Collection | Usage Page `0x000B`, Usage `0x0000` → **feature reports** |
| State Collection | Usage Page `0x000A`, Usage `0x0000` → **input report id 0x03** |
| Mechanism | `HidD_SetFeature` (Windows) = `send_feature_report` (hidapi) |
| Reading settings | The original software never reads settings. This app has an experimental `0xA0` handshake (§15). |
| Bluetooth LE | GATT: write to `0xFEE3`, notifications to `0xFEE4` (§14) |
| Checksum | 16-bit sum of bytes from offset 3, **big-endian** |

On Linux, observed with the actual receiver connected (`x6ctl list`):

```
1d57:fa60 iface=0 usage_page=0x0001 usage=0x0006 /dev/hidraw0   (keyboard)
1d57:fa60 iface=1 usage_page=0x0001 usage=0x0002 /dev/hidraw1   (mouse)
1d57:fa60 iface=2 usage_page=0x0001 usage=0x0080 /dev/hidraw2   (system control)
1d57:fa60 iface=2 usage_page=0x000c usage=0x0001 /dev/hidraw2   (consumer)
1d57:fa60 iface=2 usage_page=0x000a usage=0x0000 /dev/hidraw2   ← status
1d57:fa60 iface=2 usage_page=0x000b usage=0x0000 /dev/hidraw2   ← configuration
1d57:fa60 iface=3 usage_page=0x0001 usage=0x0006 /dev/hidraw3
```

On Linux, the collections `0x0A` and `0x0B` share the same hidraw node (interface 2). On Windows each collection is a different *device interface*.

### 1.1 Receiver HID descriptor [hardware observation]

Read from `/sys/class/hidraw/hidraw2/device/report_descriptor` (no permissions required). Sizes with id byte included:

| Page | Id | Type | Size | Use in this app |
|---|---|---|---|---|
| 0x0001 | 0x01 | Input | 2 | system control |
| 0x000C | 0x02 | Input | 3 | consumer |
| **0x000A** | **0x03** | Input | **5** | status events (§7) |
| 0x000B | **0x04** | Feature | **52** | DPI (§5.1) |
| 0x000B | **0x05** | Feature | **13** | light (§5.2) |
| 0x000B | **0x06** | Feature | **9** | polling (§5.3) |
| 0x000B | 0x07 | Feature | 8 | [?] |
| 0x000B | **0x08** | Feature | **59** | buttons (§5.5) |
| 0x000B | **0x09** | Feature | **64** | macro chunks (§5.6) |
| 0x000B | 0x0A, 0x0B | Feature | 8 | [?] |
| 0x000B | **0x0C** | Feature | **6** | profile selection (§5.4) |
| 0x000B | 0x10, 0xA0 | Feature | 8 | [?] |
| 0x000B | 0x22, 0x28, 0x2A, 0x2D | Feature | 132 | [?] (long macros / other models?) |
| 0x000B | 0x23 | Feature | 262 | [?] |
| 0x000B | 0x29 | Feature | 129 | [?] |
| 0x000B | 0x24, 0x27, 0x2B | Feature | 8 | [?] |
| 0x000B | 0x25 | Feature | 13 | [?] (same size as 0x05) |
| 0x000B | 0x26 | Feature | 9 | [?] (same size as 0x06) |
| 0x000B | 0x2C | Feature | 4 | [?] |
| 0x000B | 0x2E | Feature | 5 | [?] |

Consequences:

- The original software pads some reports (56 bytes for 0x04, 15 for 0x05, and 10 for 0x0C). The payload and checksum fit exactly in the descriptor size, independently confirming the layouts in §5.
- This app sends the exact descriptor size with `packets::wire_bytes`. On Windows, hidapi pads the report to `FeatureReportByteLength`.
- [OBS, Windows, receiver] The receiver transiently STALLs feature requests: the first SET_FEATURE after a GET_FEATURE fails with `ERROR_GEN_FAILURE` (os error 31, "A device attached to the system is not functioning"), and a retry 50 ms later succeeds (40/40 in testing). `x6-hid` retries stalled requests up to 5 times.
- The firmware descriptor exposes report IDs 0x07, 0x0A, 0x0B, 0x10, 0xA0, and 0x22–0x2E. The original X6 software does not use these feature reports. The 0x22–0x2E range may be an extended variant: 0x25 resembles 0x05 and 0x26 resembles 0x06 [INF]. See §12 for support status.

---

## 2. USB/HID Identification

### 2.1 Device selection [OBS]

The original software loads the same DLL twice under the names `hiddriver_1.dll` and `hiddriver_2.dll`. The files are byte-for-byte identical. Each instance receives a different VID/PID through `Set_VIDPID`.

| DLL | VID/PID (`0x407443..`) | Meaning | Window messages |
|---|---|---|---|
| `hiddriver_1.dll` | `1D57:FA60` | 2.4 GHz receiver | `0x52D` (input), `0x52E` (connection) |
| `hiddriver_2.dll` | `1D57:FA61` | USB cable | `0x52F` (input), `0x530` (connection) |

Collection filter in `hiddriver.dll` `0x10001d70` [OBS]:

```
CreateFile(path) → HidD_GetAttributes → HidP_GetCaps
  "monitor" mode  : caps.UsagePage == 0x0A && caps.Usage == 0 && VID/PID match
  "feature" mode  : caps.UsagePage == 0x0B && caps.Usage == 0 && VID/PID match
```

BLE: The original calls `hid_enumerate(0x045E, 0x0040)` (`0x40f420`) and checks the `VID&02045e` / `PID&0040` strings in the `DBT_DEVICEARRIVAL` notifications. If it finds the device, it sends the configuration via **Bluetooth GATT** (`sub_405880`, APIs `BluetoothGATT*`). See §14 for this app’s BLE transport.

### 2.2 Priority [OBS] (`0x413940`)

1. If there is a wired mouse (`this+0x3dc == 1`), the wired route is used.
2. Otherwise, the wireless route is used when the receiver is present (`this+0x3d8`) and the mouse is awake and paired (`this+0x3ec`).
3. Otherwise, the software uses GATT if BLE is available (`this+0x3e0`). The polling report (0x06) is skipped on BLE.

---

## 3. Report transport

Original function `sub_413940(buf, len)` [OBS]. Implemented in `crates/x6-hid/src/lib.rs`.

### 3.1 Cable (PID FA61)

- Normal report: `SetFeature(buf, len)` once and then `Sleep(500 ms)` if successful.
- Macro (id 0x09): is divided into 3 reports of 64 bytes (§5.6). Each piece: `SetFeature(chunk, 0x40)` and `Sleep(200 ms)`. In the end, `Sleep(500 ms)`.

### 3.2 Receiver 2.4 GHz (PID FA60) and ACK

Both the USB cable and the 2.4 GHz receiver return an ACK status event for each SET_FEATURE.

```
03 <device_id> 50 <0 = ok | 1 = rejected> <report id>
```

Hardware captures show `03 10 50 00 04` as an ACK for 0x04 [OBS].

- Original [OBS]: clear the ACK flag and up to **10 attempts**: `SetFeature` + `Sleep(500 ms)`.
  The original software accepted the ACK only when the combined value `p1 | p2<<8` was zero. Since `p2` contains the report ID, it sent each report 10 times in practice.
- This app waits for an ACK whose `p2` matches the report ID. `p1 = 0` means success and `p1 = 1` returns `Error::Rejected`. With no ACK, it retries up to 10 times over the receiver or proceeds over the cable, as the original did.
- Macro: up to 10 attempts; In each one, the 3 chunks are sent with `Sleep(1000 ms)` between them (200 ms per cable). In the wireless route, **byte 1 of the last chunk is `0x0C`**.

The times are in `x6_hid::Timing::default()`.

### 3.3 Linux

- hidapi with `linux-native` (hidraw) backend.
- Permissions are required on `/dev/hidraw*` → `packaging/linux/70-x6-control.rules` (`TAG+="uaccess"`). Without the rule, `open` fails with `Permission denied` (checked).
- `send_feature_report(buf)` with `buf[0] = report id` is exactly equivalent to `HidD_SetFeature`.

---

## 4. Common format of configuration reports

```
byte 0   report ID (= command)
byte 1   total report length
byte 2   0x01   (for macros: one-based button number)
byte 3…  data
…        checksum  = Σ bytes[3 .. N) as a big-endian u16 (hi, lo)
```

| Id | Length | Contents | Original Builder | Rust |
|---|---|---|---|---|
| `0x04` | 56 | DPI + sensor flags | `0x4143a0` | `packets::dpi` |
| `0x05` | 15 | Lighting + sleep + debounce | `0x414060` | `packets::lighting` |
| `0x06` | 9 | Polling rate | `0x414060` | `packets::polling` |
| `0x08` | 59 | 18 Button Assignment | `0x4149b0` | `packets::key_map` |
| `0x09` | 131 → 3×64 | Macro of a button | `0x414700` | `packets::macro_report` + `macro_chunks` |
| `0x0C` | 10 (6 on cable) | Internal profile selection (1 of 1) | `0x414060` | `packets::profile_select` |

The original **Apply** handler (`0x414060`) sends `0x0C` on a full sync, followed by DPI, lighting, polling, button mapping, and changed macro assignments [OBS]. Its dirty flags are `this+0xf1` for DPI, `+0xfb` for lighting, `+0xf6` for polling, `+0x100` for buttons, and `+0x109+i` for macro i. X6 Control compares generated bytes against the last applied profile using `packets::diff`.

---

## 5. Configuration reports, byte by byte

Offsets such as `P+0x…` refer to fields in the original profile structure. `this+0x5dba4` points to it, and it is 0x80E0 bytes long.

### 5.1 `0x04` - DPI and sensor (56 bytes) [OBS]

| Byte | Value | Origin |
|---|---|---|
| 0 | `0x04` | |
| 1 | `0x38` | |
| 2 | `0x01` | |
| 3 | `(LOD << 4) \| angle snap` (the original only writes angle snap) | `P+0x944` |
| 4 | ripple control (0/1) | `P+0x940` |
| 5 | mask of enabled levels (bit i = level i) | `P+0x904..0x920` |
| 6 | angle snap (0/1) | `P+0x944` |
| 7 | motion sync (0/1) | `P+0x948` |
| 8..15 | low byte of `dpi_i/50 − 1`, i = 0..7 | `P+0x8c4 + 4i` |
| 16..23 | high byte of `dpi_i/50 − 1` | |
| 24 | current level + 1 (1..8) | `P+0x934` |
| 25..48 | RGB of each level: `r,g,b` × 8 | `P+0x960 + 4i` |
| 49 | `0x01` | |
| 50..51 | checksum Σ[3..50) (hi, lo) | |
| 52..55 | `0x00` | |

- DPI: The original slider ranges from 1 to 520 and displays ×50 (50–26000 DPI). On the wire, the 16-bit value is `slider − 1`, with low and high bytes stored in separate arrays. If the value is negative, both bytes are set to 0.
- The original writes angle snap to bytes 3 and 6. It stores lift-off distance at `P+0x8b4` and checks it when marking DPI dirty, but leaves it out of the report. The high nibble of byte 3 may encode LOD [INF]. This app sends the LOD in that nibble in `packets::dpi`. Its effect on the X6 remains unconfirmed (§12).

Example (factory profile):
```
04 38 01 00 00 3f 00 01 0f 17 1f 3f 6f 07 00 00 00 00 00 00 00 02 00 00 02 ff 00 00 00 ff 00 00 00 ff ff ff 00 00 ff ff ff 00 ff ff 40 00 ff ff ff 01 0e 72 00 00 00 00
```

### 5.2 `0x05` - Lighting, sleep and debounce (15 bytes) [OBS]

| Byte | Value | Origin |
|---|---|---|
| 0..2 | `05 0F 01` | |
| 3 | `mode << 4` | `P+0x94c` |
| 4 | `(deep_sleep & 0xF0) \| (9 − speed)` | `P+0x92c`, `P+0x928` |
| 5 | `((deep_sleep & 0x0F) << 4) \| level`, where level = brightness if mode ∈ {1, 9}, else `8` | `P+0x92c`, `P+0x924` |
| 6, 7, 8 | color R, G, B | `P+0x95c..0x95e` |
| 9 | standby time (0.5 min units) | `P+0x930` |
| 10 | debounce (slider value) | `P+0x958` |
| 11..12 | checksum Σ[3..11) (hi, lo) | |
| 13..14 | `0x00` | |

- Deep sleep spans 1 to 60 minutes. Its high nibble is stored in byte 4 and its low nibble in byte 5.
- Speed: slider 4–8 in the original, so the values 5..1 travel.
- Tags: "Sleep Time: X Min" shows `P+0x930 × 0.5` (`sub_4101f0`); "Deep Sleep Time: N Min" displays `P+0x92c` (`sub_410070`).
- Debounce: the byte is written directly from the slider. The original app exposes 2–25 and labels `valor × 2` ms (2 ms steps). Wired X1 hardware accepted bytes 0–4 with ACK and exact readback; OpenMouse HUB exposes 0–25: `0 = 0 ms (no debounce)` and `1–25 = 2–50 ms` by the original label. The byte-to-millisecond timing has not been independently measured; there is no 1 ms step in this encoding. A byte `1` (2 ms) click test produced clean press/release pairs with no duplicates; user testing of byte `0` (0 ms / no debounce) also worked well with no observed chatter.

Modes (index → name in `lan/EN.xml`):

| # | Mode | # | Mode |
|---|---|---|---|
| 0 | LED Off | 6 | Breathing DPI |
| 1 | Static | 7 | Rainbow Wave |
| 2 | Breathing | 8 | Lightning |
| 3 | Neon | 9 | Static Mixed Color |
| 4 | Color Breathing | 10 | Marquee |
| 5 | Static DPI | 11 | Marquee 2 |

In BLE, the original uses another combo with only the first 6 modes (`P+0x950`), sent by GATT.

The X6 appears to have one configurable LED below the center buttons [INF]. The default mode, 5 (Static DPI), shows the active DPI stage color from §5.1. The charging dock's RGB lighting is controlled separately by the dock's touch button.

Factory example: `05 0f 01 50 03 a8 00 ff 00 01 04 01 ff 00 00`

### 5.3 `0x06` - Polling rate (9 bytes) [OBS]

`06 09 01 v ~v 00 00 00 00`, where `v` is the interval in ms:

| UI Index | Original label | Hz | v |
|---|---|---|---|
| 0 | Power Saving | 125 | 8 |
| 1 | Office | 250 | 4 |
| 2 | Gaming | 500 | 2 |
| 3 | E-sports | 1000 | 1 |

No checksum; byte 4 is the one's complement of `v`. An index out of range sends 2.

### 5.4 `0x0C` - Internal profile selection (10 logical bytes, 6 on the wire) [OBS + community]

`0c 0a 01 fe 01 fe` sets the current profile to 1 and profile count to 1, each followed by its one's complement (`fe`).

- This command selects the profile. The original sends it at startup, on profile changes, and when importing or restoring, then sends every settings section.
- **Factory reset** sends `0x0C`, `0x04`, `0x05`, `0x06`, and `0x08` with the default profile through `reset_device`.
- Rust-shark reports that switching to two profiles and back to one resets profile 1. This app sends `01/01` only.
- Byte 2 of 0x04/0x05/0x08 is the profile number (always 1 in the original).

### 5.5 `0x08` - Button Mapping (59 bytes) [OBS]

```
08 3B 01  [b0 b1 b2] × 18  chk_hi chk_lo
          offset 3 + 3·slot
checksum = Σ bytes[3 .. 0x39) at 0x39 (hi) and 0x3A (lo)
```

For each slot (0..17):
1. `(b0, b1, b2) = TABLE[function]` (§6); if not found: `00 00 00`.
2. If the function is `0x10` (key/combination): `b1 = modifiers`, `b2 = HID usage`.
3. If the function is `0x11` (macro): `b1 = 0`, `b2 = slot + 1` (macro number = button number).

HID modifier bitmask values are `0x01` for Ctrl, `0x02` for Shift, `0x04` for Alt, and `0x08` for Win.

Default functions of each slot (`0x41d9d0`) [OBS]:

| Slot | Function | Slot | Function |
|---|---|---|---|
| 0 | `0x01` left click | 8 | `0x34` (?) |
| 1 | `0x02` right click. | 9–15 | `0x00` disabled |
| 2 | `0x03` click wheel | 16 | `0x0C` wheel down |
| 3 | `0x06` DPI cycle | 17 | `0x0B` wheel up |
| 4 | `0x07` DPI+ | | |
| 5 | `0x08` DPI− | | |
| 6 | `0x04` forward | | |
| 7 | `0x05` back | | |

The X1 has its own factory layout (captured on wired `1D57:2111`): slot 3 `0x06` DPI cycle, slot 4 `0x05` back, slot 5 `0x04` forward, slot 6 `0x3C` mode key, slots 7–15 unassigned (`00 00 00`), slot 16 wheel down, slot 17 wheel up. Physical buttons: slot 5 side front, slot 4 side rear, slot 3 DPI, slot 6 mode.

**Physical button map [OBS]**. The original `MS/MS_1` layout and the `skins/ms_1/mouse/1..7.png` icons identify seven physical buttons.

| No. on the official diagram | Physical button | Firmware slot (0-based) | Official control | Default function |
|---|---|---|---|---|
| 1 | Left click | 0 | `ms_1_btn_key_1` | 0x01 |
| 2 | Right click | 1 | `ms_1_btn_key_2` | 0x02 |
| 3 | Wheel click | 2 | `ms_1_btn_key_3` | 0x03 |
| 4 | Front side | 6 | `ms_1_btn_key_7` | 0x04 forward |
| 5 | Rear side | 7 | `ms_1_btn_key_8` | 0x05 back |
| 6 | Front center (behind the wheel) | 4 | `ms_1_btn_key_5` | 0x07 DPI+ |
| 7 | Rear center | 5 | `ms_1_btn_key_6` | 0x08 DPI− |

Slots 3 (DPI cycle), 8 (0x34, mode key), and 9–17 have `visible="false"` in the original layout. Assigning Play/Pause to slot 3 had no effect in testing. The UI displays the seven physical buttons from `x6_protocol::PHYSICAL_BUTTONS` and offers **Show hidden slots** for the rest.

Factory example:
```
08 3b 01 02 00 00 03 00 00 04 00 00 0d 00 00 0e 00 00 0f 00 00 06 00 00 05 00 00 3c 00 00 01 00 00 … 0a 00 00 09 00 00 00 94
```

### 5.6 `0x09` - Macro (131 logical bytes) [OBS]

The original button structure starts at `P+0x9a0` and has 18 entries with a stride of `0x4F8`.

| Byte | Value | Origin/evidence |
|---|---|---|
| 0, 1 | `09 83` | |
| 2 | button number (slot + 1) | |
| 3 | `kind`: the original copy `+0x0C`; According to community screenshots, the official software writes **2** | [OBS] field, [INF] value |
| 4, 5, 6 | Repeat mode (same byte repeated three times). 0 = N times, 1 = until another key is pressed, 2 = while held. | [OBS] dialog `0x4170e0` enables the count field for mode 0 only. Also documented by rust-shark. |
| 7 | **Repeat count** (1–255; 0 → 1) | [OBS] dialog (limits to 1..255) |
| 8..27 | 0 (ATKsoft says "UTF-8 name, 20 bytes"; the original does not write it) | |
| 28 | total number of inputs (events + long delay inputs) | |
| 29.. | 2-byte entries `[time, code]` | |
| 0x81..0x82 | checksum Σ[3..0x81) (hi, lo) | |

**Timing byte**. Bits 0–6 store the delay, bit 7 indicates release when set and press when clear; the encoder ORs `0x01` for press or `0x81` for release. The original X6 encoder computes `trunc(d/10 + 0.5)` (10 ms units):

```
if d ≤ 1270:      [tbyte(d), code]
if d > 1270:      q = d / 200, r = d − 200·q
                  [tbyte(r), code], then [q, 0x03]   (extra delay of q·200 ms, up to 10 such entries)
```

The X1 firmware uses a different timing scale (measured with wired X1 and dongle triggers): a delay byte adds that many milliseconds, not tens of milliseconds, and the `[q, 0x03]` long-delay entry adds roughly `q × 100 ms`. Failure to account for this made a requested 20 ms delay execute in ~3 ms and 300 ms in ~31 ms. `macro_report_for` therefore uses `(1 ms, threshold 127, q × 100 ms)` for `MouseModel::X1` and preserves the 10 ms / 200 ms formula for the other models:

```
X1:  if d ≤ 127:   [tbyte_ms(d), code]
     else:          q = d / 100, r = d − 100·q
                   [tbyte_ms(r), code], then [q, 0x03]
```

On X1 hardware, `repeat_mode` 0, 1, 2 and `loops` 1 or 3 all produced the same observable behaviour: the macro repeats while the physical button is held and the current cycle is aborted on release. The stored repeat fields are still emitted in the report, but X1 firmware does not appear to use them to limit execution. A warmed 20 ms macro produced 19.8 ms down and 21.0 ms up intervals; a 300 ms delay produced ~290 ms down and up intervals between events.

**Codes [OBS]**. See the name table at `0x402910` and jump table at `0x404650`. Codes include keyboard HID usages (0x04..0x65 and 0xE0..0xE7), `0x82` for Sleep, `0x88` for Kana, and the mouse buttons below.

| Code | Button |
|---|---|
| `0xF1` | Left |
| `0xF2` | Right |
| `0xF3` | Central |
| `0xF4` | Back |
| `0xF5` | Forward |

**USB transport** (`0x413940`). The body is `bytes[3..131)` (128 bytes, zero-padded). Each 64-byte chunk for i ∈ {0,1,2} is `[09, 40 (0C when wireless and i == 2), button, i, body[60i .. 60i+60)]`.
**BLE** transport: all 131 bytes at once (§14).

## 6. Button function table

### 6.1 Firmware translation table (`0x41d498`, 63 entries of 20 bytes) [OBS]

Format of each entry: `u32 id, u32 b0, u32 b1, u32 b2, u32 extra` (only `id` and the low three bytes are used). The search goes through the entire table and is left with the **last** match. It is copied verbatim to `crates/x6-protocol/src/actions.rs` (`FIRMWARE_TABLE`).

### 6.2 Internal ID ↔ original menu (`0x412860`) [OBS unless indicated]

| Id | Menu | Firmware Bytes |
|---|---|---|
| 0x00 | button_off | 01 00 00 |
| 0x01 | click (left) | 02 00 00 |
| 0x02 | menu (right) | 03 00 00 |
| 0x03 | scroll (wheel) | 04 00 00 |
| 0x04 | forward | 06 00 00 |
| 0x05 | backward | 05 00 00 |
| 0x06 | dpi_cycle | 0D 00 00 |
| 0x07 | dpi_up | 0E 00 00 |
| 0x08 | dpi_down | 0F 00 00 |
| 0x09 | double_click | 07 00 00 |
| 0x0A | fire_button | 08 00 00 |
| 0x0B | scroll_up | 09 00 00 |
| 0x0C | scroll_down | 0A 00 00 |
| 0x0D | tilt_left | 0B 00 00 |
| 0x0E | tilt_right | 0C 00 00 |
| 0x10 | shortcut (key) | 11 mod key |
| 0x11 | select_macro | 12 00 slot+1 |
| 0x16 | easy_aim | 10 00 03 |
| 0x17 | led_loop | 29 00 03 |
| 0x40 | media_player | 15 00 00 |
| 0x41 | play_pause | 18 00 00 |
| 0x42 | media_stop | 19 00 00 |
| 0x43 | pre_track | 16 00 00 |
| 0x44 | next_track | 17 00 00 |
| 0x45 | volume_up | 1B 00 00 |
| 0x46 | volume_down | 1C 00 00 |
| 0x47 | mute | 1A 00 00 |
| 0x50 | browser_home | 25 00 00 |
| 0x51 | browser_favorites | 11 03 12 (= Ctrl+Shift+O) |
| 0x52 | browser_forward | 20 00 00 |
| 0x53 | browser_backward | 21 00 00 |
| 0x54 | browser_stop | 22 00 00 |
| 0x55 | browser_refresh | 24 00 00 |
| 0x56 | browser_search | 26 00 00 |
| 0x57 | email | 1E 00 00 |
| 0x58 | calculator | 1D 00 00 |
| 0x59 | my_computer | 23 00 00 |
| 0x20 | cut | 11 01 1B (Ctrl+X) |
| 0x21 | copy | 11 01 06 (Ctrl+C) |
| 0x22 | paste | 11 01 19 (Ctrl+V) |
| 0x23 | open | 11 01 12 (Ctrl+O) |
| 0x24 | save | 11 01 16 (Ctrl+S) |
| 0x25 | find | 11 01 09 (Ctrl+F) |
| 0x26 | redo | 11 01 1C (Ctrl+Y) |
| 0x27 | undo **[INF]** | 11 01 1D (Ctrl+Z) |
| 0x28 | select_all | 11 01 04 (Ctrl+A) |
| 0x29 | print | 11 01 13 (Ctrl+P) |
| 0x2A | close_window | 11 04 3D (Alt+F4) |
| 0x2B | swap_windows | 11 04 2B (Alt+Tab) |
| 0x2C | show_desktop | 11 08 07 (Win+D) |
| 0x2D | run_command | 11 08 15 (Win+R) |
| 0x2E | lock_pc | 11 08 0F (Win+L) |
| 0x2F | **[INF]** new | 11 01 11 (Ctrl+N) |
| 0x30 | **[INF]** zoom + | 11 01 2E (Ctrl+=) |
| 0x31 | **[INF]** zoom − | 11 01 2D (Ctrl+-) |
| 0x32 | screen_capture | 11 0A 16 (Win+Shift+S) |
| 0x34 | **[?]** (defaults to slot 8) | 3C 00 00 |
| 0x36 / 0x37 / 0x38 | **[INF]** cycle profile / + / − | 34 / 35 / 36 |
| 0x13 / 0x15 / 0x73 | **[?]** | 13/2B/14 |

**Firmware pattern [INF]**. `b0` is the action code. `b0 = 0x11` selects a key with modifier `b1` and HID usage `b2`. `b0 = 0x12` selects macro number `b2`.

---

## 7. Status events (input report 0x03)

Actual five-byte format on collection `0x0A`, observed in community hardware captures and consistent with the DLL.

```
03 <device_id> <event> <p1> <p2>
```

- `device_id` is 0x10 on some X6 units and 0x85 on others. The original compares `code = b[1] | b[2]<<8` with values such as 0x1010 and 0x4010, which assumes ID 0x10. This app dispatches based on the event byte.
- The DLL [OBS `0x10001a70`] does `PostMessage(code = b1|b2<<8, value = b3|b4<<8)`.

| Event | p1 | p2 | Meaning |
|---|---|---|---|
| `0x10` | level 1..8 | – | DPI level changed with mouse button |
| `0x20` | interval ms | – | Polling changed from mouse **[INF]** |
| `0x40` (`0x41`) | status: 1 battery, 2 full, 3 charging | level 0..10 (×10%) | Battery heartbeat (~1–2 s). Some units (device ID 0x10) always read 10 on battery and only report a real level while charging; the app treats a discharging 10 as unknown |
| `0x50` | 0 OK / 1 error | report id | **ACK** from SET_FEATURE |
| `0x60` | level 1..10 | – | Battery level (rare) |
| `0x70` | mode << 4 | – | Light mode changed from mouse |
| `0x80` | profile | – | Internal profile changed |
| `0x11` | – | 0..3 | Vibration (ATKsoft, other models) **[?]** |

Receiver/cable connection and disconnection are reported by the DLL (`0x7F00` + 1/2); This app polls every 2 seconds.

## 8. Factory values and ranges

Original profile reset `0x415a70` [OBS] → `Profile::default()`.

| Field | Factory | Original UI Range |
|---|---|---|
| DPI levels 1–8 | 800, 1200, 1600, 3200, 5600, 26000, disabled, disabled | 50–26000, step 50 |
| Active levels | 1–6 | ≥ 1 |
| Current level | 2 (index 1) | |
| DPI Colors | red, green, blue, yellow, cyan, magenta, orange `#FF4000`, white | |
| Polling | 1000Hz | 4 options |
| Light mode | 5 (Static DPI) | 0–11 |
| BLE light mode | 3 | 0–5 |
| Brightness | 8 | 1–8 |
| Speed | 6 | 4–8 |
| Light color | green `#00FF00` | |
| Rest | 1 (= 0.5 min) | 1–60 (×0.5 min) |
| Deep rest | 10 min | 1–60 min |
| Debounce | 4 | 2–25 |
| LOD | 1mm | 1/2mm |
| Ripple / Angle snap / Motion sync | off / off / **on** | |
| Default macro delay | 0x232 = 562 (field `+0x06`) [?] | |

Ranges come from `MS/MS_1/*.xml` (DuiLib) included in the installer.

---

## 9. Architecture of this application

```
x6-control/
├── Cargo.toml                 workspace
├── crates/
│   ├── x6-protocol/           pure protocol code with no I/O
│   │   ├── profile.rs         Profile model, validate(), and factory defaults
│   │   ├── packets.rs         report encoders, checksum, macro chunking, and diff
│   │   ├── actions.rs         firmware table and action catalog
│   │   ├── events.rs          input report 0x03 parser
│   │   └── keys.rs            keyboard HID usages
│   └── x6-hid/                hidapi transport (hidraw / Windows HID)
│       ├── lib.rs             Device (USB or BLE), Link, MonitorMsg, and report allowlist
│       ├── hid.rs             discover(), HidDevice (ACK by ID, retries, and 0xA0 reads)
│       ├── ble.rs             BleDevice (GATT 0xFEE3/0xFEE4, btleplug)
│       └── bin/x6ctl.rs       CLI: list | ble | packets | default-profile | catalog | apply | reset | read | monitor
├── src-tauri/                 Tauri v2 application
│   ├── src/lib.rs             state, hotplug thread, commands, and events
│   ├── src/report_timing.rs   pure delivery-timing aggregation and tests
│   ├── src/raw_input_windows.rs Windows Raw Input capture for the timing test
│   ├── src/store.rs           JSON profiles (app_config_dir/profiles.json)
│   └── tauri.conf.json        Linux (deb/rpm/appimage) and Windows (nsis/msi) bundles
├── ui/                        Vite and TypeScript frontend
│   └── src/
│       ├── main.ts            DPI, Buttons and Macros, LED, Sensor, Power, Profiles, Advanced
│       ├── api.ts             invoke/listen (+ mock for browser mode)
│       ├── mock*.{ts,json}    browser mock backend
│       ├── i18n.ts            ES / EN
│       ├── fx/                 visual effects and animated controls
│       └── styles.css
├── packaging/linux/70-x6-control.rules
├── tools/re/                  installer extraction tools (§10)
└── technical.md
```

### 9.1 Contract UI ↔ backend

Commands (`invoke`):

| Command | Args | Returns |
|---|---|---|
| `get_catalog` | - | `{actions, keys, light_modes}` |
| `get_status` | - | `Status` |
| `get_store` | - | `{active, profiles[{id, profile}], last_applied}` |
| `save_profile` | `id, profile` | - (valid) |
| `create_profile` | `name, profile?` | `id` |
| `delete_profile` | `id` | - |
| `set_active` | `id` | - |
| `apply_profile` | `id, full` | number of reports sent (`full = false` → differences only) |
| `reset_device` | - | - (0x0C + full factory profile) |
| `read_from_device` | - | `Profile` (experimental, §15) |
| `fix_permissions` | - | - (Linux: install udev rule with `pkexec`) |
| `preview_packets` | `profile` | `[(section, hex)]` |
| `measure_report_timing` | `duration_ms` (1000–30000; UI uses 10000) | `ReportTiming` `{..., log_path}` (Windows only; sets device busy while running; appends to `app_log_dir()/report-timing.log` JSONL and writes the latest `report-timing.json` with timestamp, model, link, result) |

Events received with `listen` include `device-status` (`Status`), `device-event` (`MonitorMsg`), `apply-progress` (`{done, total}`), and `report-timing-progress` (`{reports, elapsed_ms}`).

### 9.2 Profile JSON Model

Obtained with `x6ctl default-profile`. Button actions use `{"type":"function","id":N}`, `{"type":"shortcut","modifiers":M,"key":K}`, or `{"type":"macro"}` along with `macro_def`.

### 9.3 Compile

```bash
npm ci
npm run tauri dev          # development
npm run tauri build        # packages
cargo test -p x6-protocol  # protocol tests
cargo run -p x6-hid --bin x6ctl -- list
npm run dev                # browser UI with the mock backend
```

See the [Windows and Linux requirements](README.md) and the [development guide](docs/development.md) for dependencies, packaging, and verification.

### 9.4 How to add a new function

1. If the protocol changes: edit `x6-protocol` and add a test with the expected bytes.
2. Add profile fields to `Profile`, `types.ts`, and the relevant view. Use `#[serde(default)]` to keep existing profiles readable.
3. For a new report, add a `Section` variant, an encoder in `packets.rs`, and include it in `full_profile` and `diff`.

---

## 10. Protocol analysis (reproducible without REA)

Installer: `ATTACK SHARK X6 SOFT.exe`, Inno Setup 6.1 (Unicode), SHA-256 `7ebfefbbfea632830f31490126240e089ad64b441ab6c37102b8eb3add94d283`.

1. **Decompress** with `tools/re/inno_lzma_carve.py`. It finds the `zlb\x1a` signature, reads the five-byte LZMA1 properties, and uses Python's `lzma` to decompress the raw stream. The result is a single 8,085,057-byte block of concatenated files.
2. **Extract PE files** with `tools/re/carve_pe.py`. It finds MZ/PE headers and cuts at the final section. The block contains ISTask.dll, two hiddriver copies, hidapi.dll, the 637,440-byte main executable, DuiLib.dll, DuiLib_d.dll, Hook.dll, and MSVC runtimes. It also contains UI and language XML (`lan/*.xml`), PNG assets, and `CONFIG.ini`.
3. **Reverse the Inno call filter** with `tools/re/inno_unfilter_calls.py`. Inno Setup 5.2 and later transform E8/E9 operands in 64 KiB blocks, using block-relative addresses and adjusting the high byte when bit 23 is set. Reversing the filter restores the call targets.
   - Main app after filter: SHA-256 `154b825d700231f980883376f332fe78b93d295aa5ce8ef839ab41341aba8f6e`
   - hiddriver after filter: `f9efbf0630218b3e13e894b132d77ceb16113acef1bc841e25af8ce57eac39f4`
4. Disassembling those binaries (§11) and reading `.rdata` tables with `struct` from Python.

```bash
python3 tools/re/inno_lzma_carve.py "ATTACK SHARK X6 SOFT.exe" out/
python3 tools/re/carve_pe.py out/chunk_0012ce00.bin out/
python3 tools/re/inno_unfilter_calls.py out/pe_002a7ffc.bin main.exe
```

A disassembler such as Ghidra, Cutter/Rizin, or IDA Free can inspect the addresses listed in §11.

---

## 11. Original software map (reference)

Main App (`main.exe` after filter, base 0x400000, x86, DuiLib):

| Address | Function |
|---|---|
| `0x40e870` | Window initialization. Finds controls and uses `hiddriver_*.dll`, `Set_VIDPID`, `Open_DevMonitor`, and BLE `hid_enumerate`. |
| `0x407443..0x40745e` | VID/PID constants (`mov [esi+0x60..0x6c]`) |
| `0x4089d0` | Window procedure (messages `0x52D`–`0x531`, `0x468`, and others). |
| `0x40f670` | Refresh the UI from the profile (field map → control) |
| `0x4101f0` / `0x410070` | Sleep/Deep Sleep Labels |
| `0x411510` | Options handler: DPI levels, polling, LOD, ripple, angle, motion |
| `0x412860` | Button menu: name → internal id |
| `0x413300` / `0x413430` | Receiver/cable connection + events |
| `0x4135f0` | Event Decoder `0x1010..0x8010` |
| `0x413940` | Sends reports over USB, receiver, or BLE. Handles macro chunking and retries. |
| `0x413cf0` | Compare current and saved profile → dirty flags |
| `0x414060` | Apply handler. Coordinates profile selection, lighting (0x05), and polling (0x06). |
| `0x4143a0` | DPI Constructor 0x04 |
| `0x414700` | Macro constructor 0x09 |
| `0x4149b0` | Button Builder 0x08 |
| `0x415a70` | Factory Profile |
| `0x405880` | BLE GATT transmission |
| `0x41d498` | Function table → firmware |
| `0x41d988` / `0x41d9d0` | Button Defaults |

`hiddriver.dll` (base 0x10000000): `exp_Set_VIDPID 0x10002370`, `exp_Open_FeatureDevice 0x10002320`, `exp_SetFeature 0x10002340` (calls `HidD_SetFeature`), `exp_GetFeature 0x10001f20`, `exp_Open_DevMonitor 0x10002150`, collection filter `0x10001d70`, and input reader `0x10001a70`.

The DLL exports `Set_VIDPID(vid, pid)`, `Open_DevMonitor(hwnd, inputMsg, deviceMsg)`, `Close_DevMonitor()`, `Open_FeatureDevice()`, `Close_FeatureDevice()`, `SetFeature(buf, len)`, and `GetFeature(buf, len)`.

Other original files include `CONFIG.ini` (`[SETTING] lanId`), profiles in `ms_1\pro.data`, macros in `ms_1\macro.data`, and `Hook.dll` for recording global mouse and keyboard input. X6 Control stores profiles and macros in JSON and uses its own input handling.

---

## 12. Unknowns and pending work

| # | Theme | Status |
|---|---|---|
| 1 | LOD | The original never sends it. This app puts it in the high nibble of byte 3 of 0x04 (community: 0 = 1 mm, 1 = 2 mm, 2 = 0.7 mm). Rust-shark measured **no effect** on the X6 → marked experimental |
| 2 | Macro Byte 3 (`kind`) | 2 is used (community cited value); the field comes from `+0x0C` |
| 3 | Byte 49 of 0x04 (DPI flag) | **[?]** |
| 4 | IDs `0x13`, `0x15`, `0x73` | Unknown. According to ATKsoft, `0x34` maps to firmware `0x3C` (mode key), and `0x36/37/38` map to firmware `0x34/35/36` (profile cycle/up/down). |
| 5 | BLE lighting mode | The BLE link uses `ble_light_mode` in byte 3 [INF]. The original software exposes a separate selector. |
| 6 | Read Configuration (`0xA0`) | Implemented as experimental; not confirmed on this hardware |
| 7 | Feature IDs 0x07, 0x0A, 0x22–0x2E | Unused. Reports 0x10 and 0x0B are blocked (§16). |
| 8 | Alternative firmware PIDs | Rust-shark mentions `0xFA62`/`0xFA56` and an X6 with USB PID `0x2055` and BLE PID `0x0085`. These are currently unsupported. |
| 9b | Event `0x01` (p1 = p2 = 0) | Arrives when opening the device; meaning **[?]** |
| 9 | Hardware verification | DPI and lighting test fixtures match real captures byte for byte. A receiver (1d57:fa60, device ID 0x10) acknowledged 0x0C, 0x04, 0x05, 0x06, and 0x08 with `03 10 50 00 <id>`. The battery heartbeat reported `state=1, level=10`. Macro behavior on hardware remains unverified. |

## 13. How to verify or discover more without REA

- **USB capture on Windows**. USBPcap and Wireshark can capture configuration changes from the original software. Filter SET_REPORT with `usbhid.setup.bRequest == 0x09` and compare the resulting reports with `x6ctl packets profile.json` and §5.
- **USB capture on Linux**. Load `usbmon` with `modprobe usbmon` and capture from `usbmonN` in Wireshark. The original software can run in a VM with USB passthrough.
- **Events**. `x6ctl monitor` prints decoded input report 0x03 as `MonitorMsg::Event` and other reports as `MonitorMsg::Raw`.
- **Hypothesis testing**: the protocol is pure and tested. Change the constructor, add the test with the expected bytes and test it with `x6ctl apply`.
- **HID descriptor**. Run `cat /sys/class/hidraw/hidraw2/device/report_descriptor | xxd` or use `hid-decode` from hid-tools to inspect feature-report lengths by ID.

---

## 14. Bluetooth LE [OBS `sub_405880`]

- The original enumerates `GUID_BLUETOOTHLE_DEVICE_INTERFACE` (`6e3bb679-4372-40c8-9eaa-4509df260cd8`), walks the GATT services, and selects the characteristic with short UUID `0xFEE3` (`if (uuid == 0xfee3)`).
- It sends the full logical report (56 bytes for 0x04, 15 for 0x05, 59 for 0x08, and 131 for 0x09) in a reliable-write transaction using `BluetoothGATTBeginReliableWrite`, `SetCharacteristicValue`, and `EndReliableWrite`.
- Notifications on `0xFEE4` carry `<device_id> <event> <p1> <p2>`, equivalent to input report 0x03 without its report ID. On X1 hardware (`X1-BT1`) notifications on `0xFEE4` do include ACKs after every write (`b1 50 00 0c`, `b1 50 00 04`, `b1 50 00 05`, `b1 50 00 08`, `b1 50 00 09`). When FEE4 notifications are subscribed, `BleDevice::send` waits for the matching ACK with 3 attempts and a 500 ms timeout (shared retry helper, table-tested); if notifications cannot be subscribed it falls back to the fixed 300 ms spacing.
- Polling (0x06) is not sent over BLE.
- The original recognizes the BLE connection by VID `0x045E` / PID `0x0040`.
- `crates/x6-hid/src/ble.rs` uses btleplug on Linux (BlueZ) and Windows (WinRT). Discovery considers only already connected devices that expose 0xFEE3. It uses writes with response, and BlueZ or WinRT handles long writes. The app tries USB cable, receiver, then BLE and polls BLE every 10 seconds.
- Verified on X1 (`X1-BT1`, BlueZ 5.72 over an attached Intel radio, `btmon` capture): BLE apply sent 4 reports (`0C`, `04`, `05`, `08`, no `06`) at handle `0x0019` and received 4 FEE4 ACKs. The 0x05 wire payload used `ble_light_mode`, not `lighting.mode` (profile `lighting.mode=9`, `ble_light_mode=2` produced `05 0f 01 20 03 a8 ff 00 00 01 04 01 cf 00 00`). The macro 0x09 report was written as one 131-byte ATT Write Request (not three chunks) and ACKed; pressing the assigned slot 5 button produced keyboard HID report notifications on `2A4D` report-id-1 characteristic `char003b`: `00 00 08 00 00 00 00 00` (down) and `00 00 00 00 00 00 00 00` (up). `read` returns `operation not supported over Ble` as a clean error. `BleDevice::send` runs the same `check_writable` guard before writing (`ble_write_guard_matches_shared_allowlist`).
- BlueZ's HID-over-GATT profile needs `/dev/uhid`; the WSL kernel has no `uhid` module, so `bluetoothd` logged `input-hog profile accept failed` and hid service `0x1812` from the GATT object tree. Running `bluetoothd -P hog` exposes the HID service so its `2A4D` report characteristics can be subscribed manually; report reference values were `0101` (id 1 input, keyboard), `0201` (id 2 input, mouse), `0801`, `0401`, `0601`, `3201` inputs and `0102`, `0502` outputs.
- First you have to pair and connect the mouse from the system's Bluetooth settings.

## 15. Reading configuration (experimental)

The official software exports `GetFeature` without calling it to read settings. ATKsoft and rust-shark document the following handshake.

```
SET_FEATURE  a0 <id> <logical length> 00 <param> 00 00 00   (param: 1 = profile, macro ID for 0x09, 0 for 0x0C)
wait ~250 ms
GET_FEATURE  a0          → byte 1 == 0x01 ⇒ granted
GET_FEATURE  <id>        → report with the same layout as the write
```

- Implemented in `HidDevice::read_report` / `read_profile` and decoded in `packets::decode_*` (with round-trip tests).
- Rust-shark reports that repeated reads or concurrent readers can lock the receiver for about one minute. The app places the operation under **Advanced**, requests confirmation, and waits 400 ms between reads.
- Macro write (`0x09`, `param = slot + 1`) returns only the first 64 payload bytes because the `0x09` descriptor is 64 bytes. That covers the header, repeat/count fields and the first entries, but not the full 131-byte macro or its checksum. On wired X1, both a short macro and a 20-event macro with a long delay (count byte 21) were accepted with ACK `0x09` using the 500 ms wired spacing.
- Full macro readback works over wired X1: after the `0xA0` handshake, `GET_FEATURE(0x09)` with a 131-byte buffer returns the complete logical macro, even though the HID descriptor declares 64 bytes. The returned checksum at bytes `0x81..0x83` is little-endian (low byte first), opposite to the hi-lo order used by writes and other report readbacks; `decode_macro_for` accepts both. `read` now follows every macro-bound slot after decoding the key map, so macro bodies and the 20 ms/300 ms X1 timing round-trip in the JSON profile. Probing feature reports `0x22`, `0x28`, `0x2A`, and `0x2D` with the same handshake granted 132-byte replies but all payload bytes were zero (only the report id, length, and param echo); they do not expose macro data. Empty macro slots read back with the entire body `0xFF..FF` and a firmware checksum `82 7D` for the `0xFF` body (sum `0x7D82`, little-endian).
- On the 2.4 GHz dongle (`1D57:FA60`), the X1 default profile (5 reports) applied with ACK in ~1.1 s; a macro profile (5 reports + `0x09` chunks at 1 s gaps) applied with ACK in ~4.1 s. Triggering the slot 5 macro from the physical button produced keyboard reports (`00 00 04 …` down, `00 00 00 …` up) on the keyboard interface. Factory HID state was restored and byte-verified through `0x04`, `0x05`, `0x06`, `0x08` and macro `0x09` readback.
- Wired X1 (`1D57:2111`) applied the same macro profile (7 reports: `0C`, `04`, `05`, `06`, `08`, `09` × 2, all ACKed). With the corrected X1 timing: slot 4 (rear side button, 20 ms macro) produced down/up intervals of 19.8/21.0 ms and repeated while held; slot 5 (front side button, 300 ms macro) produced ~290 ms intervals, also repeating while held and aborting on release. After testing, factory state was restored over wired transport and readback matched the original `0x04`, `0x05`, `0x06`, `0x08` backups; macro slots 0, 1, 3, 4, 5 and 6 read back all `FF`.

## 16. Security: blocked reports

`packets::WRITABLE_REPORTS = [0x04, 0x05, 0x06, 0x08, 0x09, 0x0C, 0xA0]`. The transport rejects any other id (`Error::Forbidden`):

| Id | Risk (community) |
|---|---|
| `0x10` | Enter **bootloader mode** |
| `0x0B` | Version when reading; writing **unlinks the receiver** |
| `0x0A` | Profile blob (128 bytes), unknown |
| `0x07` | "Wake" or vibration, unknown |

## 17. Open-source references

Projects reviewed (only facts have been used, no code copied):

| Project | License | Evidence |
|---|---|---|
| [blak0p/attack-shark-linux](https://github.com/blak0p/attack-shark-linux) | MIT | USB captures from the original software. Factory 0x04 (`04380100003f00010f171f3f6f07…010e72`) and 0x05 (`050f015003a800ff00010401ff`) match the encoder byte for byte in the `*_matches_hardware_capture` tests. Confirms the ACK format and 52-byte transfer. |
| [Abosmra/rust-shark](https://github.com/Abosmra/rust-shark) | MIT | `03 dev evt p1 p2` format, macro repeat modes, F1/F2 mouse codes, high-nibble LOD with no observed effect, limitations around 0x10 and reads, and profile selection through `0x0C`. |
| [grivia0/ATKsoft](https://github.com/grivia0/ATKsoft) | MIT | `0xA0` read handshake, F1–F5 codes, firmware actions (0x34/35/36 for profiles, 0x3C for mode, 0x40 for polling cycle), and EPIPE for a 56-byte USB write on Linux. The X6 uses linear DPI encoding and ATKsoft uses a PAW3311 lookup table. |
| [lucasbrito-wdt/attack-shark-configurator](https://github.com/lucasbrito-wdt/attack-shark-configurator) | GPL-3.0 | BLE: 0xFEE3 (reliable write) and 0xFEE4 (notify), confirmed in the original binary |
| [alexandrewillame/shark-deck](https://github.com/alexandrewillame/shark-deck) | GPL-3.0 | 0x10 = bootloader, 0x0B = unbind, X6 with device id 0x10 or 0x85 |

Discrepancies resolved with evidence from the official binary:
- **DPI** uses linear encoding, `dpi/50 − 1`, as observed at `0x4143a0` and in USB captures.
- **Byte 3/6 of 0x04**: angle snap (original); LOD only at high nibble.
- **Lighting speed** uses `9 − speed` [OBS].
- **Debounce**: Slider value 2–25 in the original, labeled ×2 ms [OBS]. OpenMouse HUB exposes 0–25; 0 was read back exactly on wired X1 and works well in user click testing.
- **0x08 checksum** uses the big-endian 16-bit value at 0x39–0x3A [OBS]. ATKsoft writes only the low byte.

## 18. Report delivery timing test

- Windows-only Raw Input capture in `src-tauri/src/raw_input_windows.rs`: creates a hidden top-level window, registers mouse usage page `0x01` / usage `0x02` with `RIDEV_INPUTSINK`, timestamps each `WM_INPUT` with `QueryPerformanceCounter` immediately after `GetRawInputData`, stops after the requested duration with a 25 ms `WM_TIMER`, and emits progress every 100 ms. It requires no admin rights, driver, ETW session, or system tweak, and runs while the app marks itself busy (Apply/reset disabled).
- The capture runs on a dedicated thread with `THREAD_PRIORITY_TIME_CRITICAL`, power throttling disabled, and MMCSS critical priority; the hidden message-only window is registered with mouse usage page `0x01` / usage `0x02` and flags `0x8100` (fallback `RIDEV_INPUTSINK`). Reports are filtered to the active model's vendor/product IDs; per-report `RIM_INPUT`/`RIM_INPUTSINK` counts and ignored reports are recorded; the WndProc calls `DefWindowProcW` after `WM_INPUT`; `QueryPerformanceCounter` timestamps are taken on each report.
- `src-tauri/src/report_timing.rs` aggregates intervals in microseconds: `reports`, `average_hz` (from mean interval), min/median/p95/p99/p99.9/max/mean/stdev, gaps >1/2/5/8/10/16 ms, foreground ratio, and a 61-bin histogram (50 µs bars covering <3 ms, last bin ≥3 ms). It warns when 0 or fewer than 20 reports arrive. Best-effort device name uses `GetRawInputDeviceInfoW` once per device.
- Persistence: every completed run appends a JSONL summary entry to `app_log_dir()/report-timing.log`, writes the latest summary to `report-timing.json`, and writes the full raw interval array to `report-timing-detail-<timestamp_ms>.json`; `ReportTiming.log_path` and `detail_path` carry the paths back to the UI.
- UI: Sensor view card "Report delivery timing" with a 10 s run, live progress, stats grid, histogram bars, and explicit text that this measures host delivery timing, not click-to-photon or sensor latency. The button is disabled off Windows.
- Persistence: every completed run appends a JSONL entry `{timestamp_ms, model, link, result}` to `app_log_dir()/report-timing.log` and writes the latest pretty copy to `report-timing.json`; `ReportTiming.log_path` carries the log file path back to the UI.
- Verification: Rust unit tests cover empty capture, steady 1000 Hz intervals, gap counting/histogram overflow, interpolated percentiles, jitter stdev, bucket boundaries, invalid intervals and battery logic (9/9 pass on Windows). Smoke test of the built probe: 1.2 s idle -> 0 reports + warning; OS-injected motion over 2 s -> 99 reports, 61.6 Hz average, clean exit (the initial double-free in cleanup was fixed by using `Box::into_raw`). The test is read-only.
- Live wired X1 (`1D57:2111`, interface `MI_01`, model `x1`, link `wired`) app-card runs, logged to `%LOCALAPPDATA%\dev.openmousehub.app\logs\report-timing.log` (first batch instance path `#9&3b3cd037`; second batch `#8&91b2343`):
  - First batch: run 1 (4017 reports, 402.1 Hz average, median 1002.3 µs, p95 8.57 ms, p99 9.98 ms, max 16.0 ms, 864 gaps >2 ms, 827 >5 ms); run 2 (2216 reports, 221.4 Hz, median 3010.1 µs, p95 8.95 ms, p99 10.62 ms, max 16.0 ms, 1127 >2 ms, 1089 >5 ms); run 3 (8778 reports, 877.7 Hz, median 997.8 µs, p95 1.47 ms, p99 7.99 ms, max 28.75 ms, 222 >2 ms, 156 >5 ms). Run 3's histogram peaks at the 900–1000 µs bins (5709 of 8778 intervals in 900–1000 µs).
  - Second batch of six runs with the user deliberately moving the mouse in fast circular motion nonstop for each full 10 s: 1387–3575 reports, average 138.5–363.6 Hz, median 1007.4–7994.8 µs (two runs >2.8 ms), p95 8.93–9.51 ms, p99 12.75–15.93 ms, max 16.0–61.0 ms, gaps >5 ms 847–1188 per 10 s (~85–119/s). Combined histogram: 6162 of 14703 intervals (42%) >=3 ms (overflow bucket), 4241 (29%) in 950–1050 µs, 656 in 900–950 µs. The gaps are therefore not hand pauses; they are real delivery stalls in most runs, while the earlier run 3 was an outlier. Root cause is open (candidates: Windows Raw Input/host scheduling, USB path, capture-thread/UI contention). The capture registers usage page 0x01/usage 0x02 for all mice and does not filter by device; Windows also exposes other mouse-class devices alongside the X1, so per-device filtering is a pending diagnostic. A standalone background probe run was invalid (steady 8 ms / 125 Hz intervals), so only foreground app-card runs are authoritative. Device name read from Raw Input matches `VID_1D57&PID_2111`.
  - Root cause found: Windows 11 Raw Mouse Throttling (`HKCU\Control Panel\Mouse\RawMouseThrottleEnabled`, default on; duration 8 ms, leeway 2 ms) throttles background/sink Raw Input listeners to ~125 Hz. A following batch recorded per-report `RIM_INPUT` vs `RIM_INPUTSINK` flags and filtered Raw Input to the X1's model VID/PID: `ignored_reports` was 0 in every run, so other mouse devices did not contribute; `rim_input_reports` corresponded to the 1 ms bursts and `rim_inputsink_reports` to the 8 ms segments (for example `rim_in=0, rim_sink=1270` gave all ~8 ms intervals, while `rim_in=1896, rim_sink=1121` gave mixed 1 ms/8 ms). Registering with `RIDEV_INPUTSINK` alone causes packets to be classified as sink/background and throttled.
  - Fix: register mouse Raw Input with the undocumented `0x8000` flag together with `RIDEV_INPUTSINK` (`dwFlags = 0x8100`), falling back to plain `RIDEV_INPUTSINK` if registration is rejected. The kernel bypasses Raw Mouse Throttling for listeners carrying this flag when `RawMouseThrottleForced = 0` (default). No registry or system change is made.
  - Verification after the flag change (wired X1, fast circular motion, 10 s runs, app foreground): run 1: 10011 reports, 1000.0 Hz average, median 996.9 µs, p95 1.274 ms, p99 1.693 ms, p99.9 2.191 ms, max 2.465 ms, gaps >2 ms 24, gaps >5 ms 0, gaps >8 ms 0; run 2 had a single ~1.8 s stall (max 1.804 s, p95 1.402 ms, p99 2.015 ms); runs 3–6: 9677–9991 reports, 966.4–996.5 Hz, median 994.6–996.7 µs, p95 1.345–1.393 ms, p99 1.899–2.105 ms, p99.9 2.473–6.605 ms, gaps >5 ms 2–33, gaps >8 ms 1–5. `rim_input_reports` remained mixed in these runs (e.g. 102 vs 9909 in run 1) but all intervals were unthrottled, confirming the flag applies to sink-classified packets as well.
