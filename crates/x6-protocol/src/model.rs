use serde::{Deserialize, Serialize};

use crate::actions::ButtonAction;
use crate::profile::{
    ButtonBinding, DpiSettings, DpiStage, Lighting, PollingRate, PowerSettings, Profile, Rgb, SensorSettings,
};
use crate::{PhysicalButton, PHYSICAL_BUTTONS};

pub const VENDOR_ID_ROYUAN: u16 = 0x3151;
pub const PID_ROYUAN_DOCK_SCREEN: u16 = 0x5007;
pub const VENDOR_ID_COMPX_A: u16 = 0x248A;
pub const VENDOR_ID_COMPX_B: u16 = 0x249A;
pub const USAGE_PAGE_ROYUAN: u16 = 0xFFFF;
pub const USAGE_ROYUAN: u16 = 0x0002;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MouseModel {
    #[default]
    X6,
    X11,
    X1,
    X11Pro,
    X11Se,
    Aj159,
    Aj159Pro,
    Aj159Apex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtocolFamily {
    AttackShark,
    RoyuanPan1080,
    CompxAjazz,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DpiEncoding {
    Linear26k,
    Split40k,
    Paw3311 { max_dpi: u16 },
    DirectU16Le { max_dpi: u16 },
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ModelSpec {
    pub id: MouseModel,
    pub protocol: ProtocolFamily,
    pub name: &'static str,
    pub short_name: &'static str,
    pub sensor: &'static str,
    pub dpi_min: u16,
    pub dpi_max: u16,
    pub dpi_step_low: u16,
    pub dpi_split: u16,
    pub dpi_step_high: u16,
    pub max_polling_hz: u16,
    pub has_lod: bool,
    pub has_motion_sync: bool,
    pub has_dock_screen: bool,
    pub dock_screen_width: u16,
    pub dock_screen_height: u16,
    pub dock_screen_slots: u8,
    pub vendor_ids: &'static [u16],
    pub wired_pids: &'static [u16],
    pub dongle_pids: &'static [u16],
    pub ble_pids: &'static [u16],
    pub device_ids: &'static [u8],
    pub physical_buttons: &'static [PhysicalButton],
}

pub const PHYSICAL_BUTTONS_5: [PhysicalButton; 5] = [
    PhysicalButton { number: 1, slot: 0, key: "btn_left" },
    PhysicalButton { number: 2, slot: 1, key: "btn_right" },
    PhysicalButton { number: 3, slot: 2, key: "btn_wheel" },
    PhysicalButton { number: 4, slot: 6, key: "btn_side_front" },
    PhysicalButton { number: 5, slot: 7, key: "btn_side_rear" },
];

pub const PHYSICAL_BUTTONS_6: [PhysicalButton; 6] = [
    PhysicalButton { number: 1, slot: 0, key: "btn_left" },
    PhysicalButton { number: 2, slot: 1, key: "btn_right" },
    PhysicalButton { number: 3, slot: 2, key: "btn_wheel" },
    PhysicalButton { number: 4, slot: 6, key: "btn_side_front" },
    PhysicalButton { number: 5, slot: 7, key: "btn_side_rear" },
    PhysicalButton { number: 6, slot: 3, key: "btn_dpi" },
];

pub const PHYSICAL_BUTTONS_X1: [PhysicalButton; 7] = [
    PhysicalButton { number: 1, slot: 0, key: "btn_left" },
    PhysicalButton { number: 2, slot: 1, key: "btn_right" },
    PhysicalButton { number: 3, slot: 2, key: "btn_wheel" },
    PhysicalButton { number: 4, slot: 5, key: "btn_side_front" },
    PhysicalButton { number: 5, slot: 4, key: "btn_side_rear" },
    PhysicalButton { number: 6, slot: 3, key: "btn_dpi" },
    PhysicalButton { number: 7, slot: 6, key: "btn_mode" },
];

pub const MODEL_SPECS: [ModelSpec; 8] = [
    ModelSpec {
        id: MouseModel::X6,
        protocol: ProtocolFamily::AttackShark,
        name: "Attack Shark X6",
        short_name: "X6",
        sensor: "PAW3395",
        dpi_min: 50,
        dpi_max: 26_000,
        dpi_step_low: 50,
        dpi_split: 26_000,
        dpi_step_high: 50,
        max_polling_hz: 1000,
        has_lod: true,
        has_motion_sync: true,
        has_dock_screen: false,
        dock_screen_width: 0,
        dock_screen_height: 0,
        dock_screen_slots: 0,
        vendor_ids: &[crate::VENDOR_ID],
        wired_pids: &[0xFA61, 0x2055],
        dongle_pids: &[crate::PID_DONGLE],
        ble_pids: &[0x0040, 0x0085],
        device_ids: &[0x10, 0x85],
        physical_buttons: &PHYSICAL_BUTTONS,
    },
    ModelSpec {
        id: MouseModel::X11,
        protocol: ProtocolFamily::AttackShark,
        name: "Attack Shark X11",
        short_name: "X11",
        sensor: "PAW3311",
        dpi_min: 50,
        dpi_max: 22_000,
        dpi_step_low: 50,
        dpi_split: 10_000,
        dpi_step_high: 100,
        max_polling_hz: 1000,
        has_lod: false,
        has_motion_sync: false,
        has_dock_screen: false,
        dock_screen_width: 0,
        dock_screen_height: 0,
        dock_screen_slots: 0,
        vendor_ids: &[crate::VENDOR_ID],
        wired_pids: &[0xFA55],
        dongle_pids: &[crate::PID_DONGLE],
        ble_pids: &[0x0055],
        device_ids: &[0x55],
        physical_buttons: &PHYSICAL_BUTTONS_5,
    },
    ModelSpec {
        id: MouseModel::X1,
        protocol: ProtocolFamily::AttackShark,
        name: "Attack Shark X1",
        short_name: "X1",
        sensor: "PAW3395 Pro",
        dpi_min: 50,
        dpi_max: 40_000,
        dpi_step_low: 50,
        dpi_split: 26_000,
        dpi_step_high: 100,
        max_polling_hz: 1000,
        has_lod: true,
        has_motion_sync: true,
        has_dock_screen: false,
        dock_screen_width: 0,
        dock_screen_height: 0,
        dock_screen_slots: 0,
        vendor_ids: &[crate::VENDOR_ID],
        wired_pids: &[0x2111],
        dongle_pids: &[crate::PID_DONGLE],
        ble_pids: &[0x00B1],
        device_ids: &[0xB1],
        physical_buttons: &PHYSICAL_BUTTONS_X1,
    },
    ModelSpec {
        id: MouseModel::X11Pro,
        protocol: ProtocolFamily::AttackShark,
        name: "Attack Shark X11 Pro",
        short_name: "X11 Pro",
        sensor: "PAW3311",
        dpi_min: 50,
        dpi_max: 24_000,
        dpi_step_low: 50,
        dpi_split: 10_000,
        dpi_step_high: 100,
        max_polling_hz: 1000,
        has_lod: false,
        has_motion_sync: false,
        has_dock_screen: false,
        dock_screen_width: 0,
        dock_screen_height: 0,
        dock_screen_slots: 0,
        vendor_ids: &[crate::VENDOR_ID],
        wired_pids: &[0x211D],
        dongle_pids: &[crate::PID_DONGLE],
        ble_pids: &[0x00BE],
        device_ids: &[0xBE],
        physical_buttons: &PHYSICAL_BUTTONS_5,
    },
    ModelSpec {
        id: MouseModel::X11Se,
        protocol: ProtocolFamily::AttackShark,
        name: "Attack Shark X11 SE",
        short_name: "X11 SE",
        sensor: "PAW3311",
        dpi_min: 50,
        dpi_max: 24_000,
        dpi_step_low: 50,
        dpi_split: 10_000,
        dpi_step_high: 100,
        max_polling_hz: 1000,
        has_lod: false,
        has_motion_sync: false,
        has_dock_screen: false,
        dock_screen_width: 0,
        dock_screen_height: 0,
        dock_screen_slots: 0,
        vendor_ids: &[crate::VENDOR_ID],
        wired_pids: &[0x2125],
        dongle_pids: &[crate::PID_DONGLE],
        ble_pids: &[0x0007],
        device_ids: &[0x07],
        physical_buttons: &PHYSICAL_BUTTONS_5,
    },
    ModelSpec {
        id: MouseModel::Aj159,
        protocol: ProtocolFamily::CompxAjazz,
        name: "Ajazz AJ159 / AJ159P",
        short_name: "AJ159",
        sensor: "PAW3395",
        dpi_min: 50,
        dpi_max: 26_000,
        dpi_step_low: 50,
        dpi_split: 26_000,
        dpi_step_high: 50,
        max_polling_hz: 1000,
        has_lod: true,
        has_motion_sync: true,
        has_dock_screen: false,
        dock_screen_width: 0,
        dock_screen_height: 0,
        dock_screen_slots: 0,
        vendor_ids: &[VENDOR_ID_COMPX_A, VENDOR_ID_COMPX_B],
        wired_pids: &[0x5C2E, 0x5D2E, 0x5E2E, 0x5B2E],
        dongle_pids: &[0x5C2F, 0x5B2F],
        ble_pids: &[],
        device_ids: &[],
        physical_buttons: &PHYSICAL_BUTTONS_6,
    },
    ModelSpec {
        id: MouseModel::Aj159Pro,
        protocol: ProtocolFamily::RoyuanPan1080,
        name: "Ajazz AJ159 PRO",
        short_name: "AJ159 PRO",
        sensor: "PAW3395 (8K)",
        dpi_min: 50,
        dpi_max: 32_000,
        dpi_step_low: 50,
        dpi_split: 32_000,
        dpi_step_high: 50,
        max_polling_hz: 8000,
        has_lod: true,
        has_motion_sync: true,
        has_dock_screen: false,
        dock_screen_width: 0,
        dock_screen_height: 0,
        dock_screen_slots: 0,
        vendor_ids: &[VENDOR_ID_ROYUAN],
        wired_pids: &[0x4026],
        dongle_pids: &[0x5008],
        ble_pids: &[],
        device_ids: &[],
        physical_buttons: &PHYSICAL_BUTTONS_5,
    },
    ModelSpec {
        id: MouseModel::Aj159Apex,
        protocol: ProtocolFamily::RoyuanPan1080,
        name: "Ajazz AJ159 APEX",
        short_name: "AJ159 APEX",
        sensor: "PAW3950 (8K)",
        dpi_min: 50,
        dpi_max: 42_000,
        dpi_step_low: 50,
        dpi_split: 42_000,
        dpi_step_high: 50,
        max_polling_hz: 8000,
        has_lod: true,
        has_motion_sync: true,
        has_dock_screen: true,
        dock_screen_width: 128,
        dock_screen_height: 128,
        dock_screen_slots: 5,
        vendor_ids: &[VENDOR_ID_ROYUAN],
        wired_pids: &[0x4026],
        dongle_pids: &[0x5008],
        ble_pids: &[],
        device_ids: &[],
        physical_buttons: &PHYSICAL_BUTTONS_5,
    },
];

pub const PAW3311_T1: [u8; 220] = [
    1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 14, 15, 16, 17, 18, 19, 21, 22, 23,
    24, 25, 27, 28, 29, 30, 31, 32, 34, 35, 36, 37, 38, 39, 41, 42, 43, 44, 45, 47,
    48, 49, 50, 51, 52, 54, 55, 56, 57, 58, 59, 61, 62, 63, 64, 65, 67, 68, 69, 70,
    71, 72, 74, 75, 76, 77, 78, 79, 81, 82, 83, 84, 85, 87, 88, 89, 90, 91, 92, 94,
    95, 96, 97, 98, 99, 101, 102, 103, 104, 105, 107, 108, 109, 110, 111, 112, 114, 115, 116, 117,
    118, 119, 121, 122, 123, 124, 125, 127, 128, 129, 130, 131, 132, 134, 135, 136, 137, 138, 139, 141,
    142, 143, 144, 145, 147, 148, 149, 150, 151, 152, 154, 155, 156, 157, 158, 159, 161, 162, 163, 164,
    165, 167, 168, 169, 170, 171, 172, 174, 175, 176, 177, 178, 179, 181, 182, 183, 184, 185, 187, 188,
    189, 190, 191, 192, 194, 195, 196, 197, 198, 199, 201, 202, 203, 204, 205, 207, 208, 209, 210, 211,
    212, 214, 215, 216, 217, 218, 219, 221, 222, 223, 224, 225, 227, 228, 229, 230, 231, 232, 234, 235,
    118, 119, 121, 122, 123, 124, 125, 127, 128, 129, 130, 131, 132, 134, 135, 136, 137, 138, 139, 141,
];

pub const PAW3311_T2: [u8; 80] = [
    142, 143, 144, 145, 147, 148, 149, 150, 151, 152, 154, 155, 156, 157, 158, 159, 161, 162, 163, 164,
    165, 167, 168, 169, 170, 171, 172, 174, 175, 176, 177, 178, 179, 181, 182, 183, 184, 185, 187, 188,
    189, 190, 191, 192, 194, 195, 196, 197, 198, 199, 201, 202, 203, 204, 205, 207, 208, 209, 210, 211,
    212, 214, 215, 216, 217, 218, 219, 221, 222, 223, 224, 225, 227, 228, 229, 230, 231, 232, 234, 235,
];

pub const PAW3311_T3: [u8; 21] = [
    235, 118, 119, 121, 122, 123, 124, 125, 127, 128, 129, 130, 131, 132, 134, 135, 136, 137, 138, 139, 141,
];

impl MouseModel {
    pub const fn spec(self) -> &'static ModelSpec {
        match self {
            Self::X6 => &MODEL_SPECS[0],
            Self::X11 => &MODEL_SPECS[1],
            Self::X1 => &MODEL_SPECS[2],
            Self::X11Pro => &MODEL_SPECS[3],
            Self::X11Se => &MODEL_SPECS[4],
            Self::Aj159 => &MODEL_SPECS[5],
            Self::Aj159Pro => &MODEL_SPECS[6],
            Self::Aj159Apex => &MODEL_SPECS[7],
        }
    }

    pub const fn protocol(self) -> ProtocolFamily {
        self.spec().protocol
    }

    pub const fn dpi_encoding(self) -> DpiEncoding {
        match self {
            Self::X6 | Self::Aj159 => DpiEncoding::Linear26k,
            Self::X1 => DpiEncoding::Split40k,
            Self::X11 => DpiEncoding::Paw3311 { max_dpi: 22_000 },
            Self::X11Pro | Self::X11Se => DpiEncoding::Paw3311 { max_dpi: 24_000 },
            Self::Aj159Pro => DpiEncoding::DirectU16Le { max_dpi: 32_000 },
            Self::Aj159Apex => DpiEncoding::DirectU16Le { max_dpi: 42_000 },
        }
    }

    pub fn is_supported_vendor(vid: u16) -> bool {
        matches!(vid, crate::VENDOR_ID | VENDOR_ID_ROYUAN | VENDOR_ID_COMPX_A | VENDOR_ID_COMPX_B)
    }

    pub fn from_wired_pid(pid: u16) -> Option<Self> {
        MODEL_SPECS.iter().find(|s| s.wired_pids.contains(&pid)).map(|s| s.id)
    }

    pub fn from_usb(vid: u16, pid: u16, product: Option<&str>) -> Option<(Self, bool)> {
        if vid == crate::VENDOR_ID {
            if pid == crate::PID_DONGLE {
                return None;
            }
            return Self::from_wired_pid(pid).map(|m| (m, false));
        }
        if vid == VENDOR_ID_ROYUAN {
            let wireless = match pid {
                0x4026 => false,
                0x5008 => true,
                _ => return None,
            };
            let upper = product.unwrap_or("").to_ascii_uppercase();
            let model = if upper.contains("APEX") || upper.contains("3950") {
                Self::Aj159Apex
            } else {
                Self::Aj159Pro
            };
            return Some((model, wireless));
        }
        if vid == VENDOR_ID_COMPX_A || vid == VENDOR_ID_COMPX_B {
            return match pid {
                0x5C2E | 0x5D2E | 0x5E2E | 0x5B2E => Some((Self::Aj159, false)),
                0x5C2F | 0x5B2F => Some((Self::Aj159, true)),
                _ => None,
            };
        }
        None
    }

    pub fn is_wired_pid(pid: u16) -> bool {
        Self::from_wired_pid(pid).is_some()
    }

    pub fn from_device_id(device_id: u8) -> Option<Self> {
        MODEL_SPECS.iter().find(|s| s.device_ids.contains(&device_id)).map(|s| s.id)
    }

    pub fn from_ble_name(name: &str) -> Option<Self> {
        let u = name.to_ascii_uppercase();
        if u.contains("AJ159") && u.contains("APEX") {
            Some(Self::Aj159Apex)
        } else if u.contains("AJ159") && u.contains("PRO") {
            Some(Self::Aj159Pro)
        } else if u.contains("AJ159") {
            Some(Self::Aj159)
        } else if u.contains("X11PRO") || u.contains("X11 PRO") {
            Some(Self::X11Pro)
        } else if u.contains("X11SE") || u.contains("X11 SE") {
            Some(Self::X11Se)
        } else if u.contains("X11") {
            Some(Self::X11)
        } else if u.contains("X1") {
            Some(Self::X1)
        } else if u.contains("X6") {
            Some(Self::X6)
        } else {
            None
        }
    }

    pub fn from_cli_str(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "x6" => Some(Self::X6),
            "x11" => Some(Self::X11),
            "x1" => Some(Self::X1),
            "x11pro" | "x11_pro" | "x11-pro" => Some(Self::X11Pro),
            "x11se" | "x11_se" | "x11-se" => Some(Self::X11Se),
            "aj159" | "aj159p" => Some(Self::Aj159),
            "aj159pro" | "aj159_pro" | "aj159-pro" => Some(Self::Aj159Pro),
            "aj159apex" | "aj159_apex" | "aj159-apex" => Some(Self::Aj159Apex),
            _ => None,
        }
    }

    pub fn validate_dpi(self, dpi: u16) -> bool {
        let sp = self.spec();
        if dpi < sp.dpi_min || dpi > sp.dpi_max {
            return false;
        }
        if dpi <= sp.dpi_split {
            dpi % sp.dpi_step_low == 0
        } else {
            dpi % sp.dpi_step_high == 0
        }
    }

    pub fn clamp_dpi(self, dpi: u16) -> u16 {
        let sp = self.spec();
        let d = dpi.clamp(sp.dpi_min, sp.dpi_max);
        let step = if d <= sp.dpi_split { sp.dpi_step_low } else { sp.dpi_step_high };
        ((d + step / 2) / step) * step
    }

    pub fn default_profile(self) -> Profile {
        let sp = self.spec();
        let stage = |enabled, dpi: u16, color| DpiStage {
            enabled,
            dpi: self.clamp_dpi(dpi),
            color,
        };
        let top_dpi = sp.dpi_max.min(26_000);
        let x1 = self == MouseModel::X1;
        let funcs: [Option<u8>; crate::BUTTON_SLOTS] = if x1 {
            [
                Some(0x01), Some(0x02), Some(0x03), Some(0x06), Some(0x05), Some(0x04), Some(0x34),
                None, None, None, None, None, None, None, None, None,
                Some(0x0C), Some(0x0B),
            ]
        } else {
            [
                Some(0x01), Some(0x02), Some(0x03), Some(0x06), Some(0x07), Some(0x08), Some(0x04), Some(0x05),
                Some(0x34), Some(0), Some(0), Some(0), Some(0), Some(0), Some(0), Some(0),
                Some(0x0C), Some(0x0B),
            ]
        };
        let stages = if x1 {
            [
                stage(true, 1200, Rgb::new(255, 0, 0)),
                stage(true, 2400, Rgb::new(0, 255, 0)),
                stage(true, 3200, Rgb::new(0, 0, 255)),
                stage(true, 5600, Rgb::new(255, 255, 0)),
                stage(true, 8000, Rgb::new(0, 255, 255)),
                stage(true, 40000, Rgb::new(255, 0, 255)),
                stage(false, 50, Rgb::new(255, 64, 0)),
                stage(false, 50, Rgb::new(255, 255, 255)),
            ]
        } else {
            [
                stage(true, 800, Rgb::new(255, 0, 0)),
                stage(true, 1200, Rgb::new(0, 255, 0)),
                stage(true, 1600, Rgb::new(0, 0, 255)),
                stage(true, 3200, Rgb::new(255, 255, 0)),
                stage(true, 5600, Rgb::new(0, 255, 255)),
                stage(true, top_dpi, Rgb::new(255, 0, 255)),
                stage(false, 50, Rgb::new(255, 64, 0)),
                stage(false, 50, Rgb::new(255, 255, 255)),
            ]
        };
        Profile {
            name: "Default".into(),
            dpi: DpiSettings { stages, current: 1 },
            polling: PollingRate::Hz1000,
            lighting: Lighting { mode: if x1 { 0 } else { 5 }, brightness: 8, speed: 6, color: Rgb::new(0, 255, 0) },
            ble_light_mode: 3,
            power: PowerSettings { sleep_half_minutes: 1, deep_sleep_minutes: 10 },
            sensor: SensorSettings {
                lift_off: 0,
                ripple_control: x1,
                angle_snap: false,
                motion_sync: sp.has_motion_sync,
                debounce: 4,
            },
            buttons: funcs
                .iter()
                .map(|&id| ButtonBinding {
                    action: match id {
                        Some(id) => ButtonAction::from_func_id(id),
                        None => ButtonAction::Unassigned,
                    },
                    macro_def: None,
                })
                .collect(),
        }
    }
}

pub fn paw3311_dpi_to_slider(dpi: u16, max_dpi: u16) -> u16 {
    let d = dpi.clamp(50, max_dpi);
    if d <= 10_000 {
        (d / 50).clamp(1, 200)
    } else {
        (d / 100 + 100).clamp(201, max_dpi / 100 + 100)
    }
}

pub fn paw3311_slider_to_dpi(slider: u16) -> u16 {
    if slider <= 200 {
        slider * 50
    } else {
        (slider - 100) * 100
    }
}

pub fn paw3311_encode_stage(dpi: u16, max_dpi: u16) -> (u8, u8, bool) {
    let s = paw3311_dpi_to_slider(dpi, max_dpi) as usize;
    let over_12k = s > 220;
    if s > 300 {
        let idx = ((s - 300) / 2).min(PAW3311_T3.len() - 1);
        (PAW3311_T3[idx], 1, true)
    } else if s >= 221 {
        let idx = (s - 221).min(PAW3311_T2.len() - 1);
        (PAW3311_T2[idx], 0, true)
    } else {
        let idx = s.saturating_sub(1).min(PAW3311_T1.len() - 1);
        let hi = if s >= 201 { 1 } else { 0 };
        (PAW3311_T1[idx], hi, over_12k)
    }
}

pub fn paw3311_decode_stage(lo: u8, hi: u8, over_12k: bool, max_dpi: u16) -> u16 {
    if over_12k {
        if hi != 0 {
            if let Some(idx) = PAW3311_T3.iter().position(|&v| v == lo) {
                let s = (300 + idx * 2) as u16;
                return paw3311_slider_to_dpi(s).min(max_dpi);
            }
        } else if let Some(idx) = PAW3311_T2.iter().position(|&v| v == lo) {
            let s = (221 + idx) as u16;
            return paw3311_slider_to_dpi(s).min(max_dpi);
        }
    } else if hi != 0 {
        if let Some(idx) = PAW3311_T1[200..220].iter().position(|&v| v == lo) {
            let s = (201 + idx) as u16;
            return paw3311_slider_to_dpi(s).min(max_dpi);
        }
    } else if let Some(idx) = PAW3311_T1[..200].iter().position(|&v| v == lo) {
        let s = (1 + idx) as u16;
        return paw3311_slider_to_dpi(s).min(max_dpi);
    }
    800
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x1_physical_button_slots() {
        let slots: Vec<u8> = MouseModel::X1.spec().physical_buttons.iter().map(|b| b.slot).collect();
        assert_eq!(slots, vec![0, 1, 2, 5, 4, 3, 6]);
    }

    #[test]
    fn default_buttons_are_unassigned_only_on_x1() {
        let x1 = MouseModel::X1.default_profile();
        assert_eq!(x1.buttons[7].action, ButtonAction::Unassigned);
        assert_eq!(x1.buttons[15].action, ButtonAction::Unassigned);
        let x6 = MouseModel::X6.default_profile();
        assert_eq!(x6.buttons[7].action, ButtonAction::from_func_id(0x05));
    }
}
