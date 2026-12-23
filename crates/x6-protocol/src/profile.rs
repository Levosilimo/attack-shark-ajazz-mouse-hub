//! Device-agnostic configuration model. Field ranges mirror the limits of the
//! original UI (`MS/MS_1` layout XML) so values round-trip to the firmware.

use serde::{Deserialize, Serialize};

use crate::actions::ButtonAction;
use crate::{BUTTON_SLOTS, DPI_STAGES};

pub const DPI_STEP: u16 = 50;
pub const DPI_MIN: u16 = 50;
pub const DPI_MAX: u16 = 26_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpiStage {
    pub enabled: bool,
    /// Resolution in DPI, multiple of 50 between 50 and 26000.
    pub dpi: u16,
    /// Indicator colour shown while this stage is active.
    pub color: Rgb,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpiSettings {
    pub stages: [DpiStage; DPI_STAGES],
    /// Active stage, 0-based.
    pub current: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PollingRate {
    Hz125,
    Hz250,
    Hz500,
    Hz1000,
    Hz2000,
    Hz4000,
    Hz8000,
}

impl PollingRate {
    pub fn hz(self) -> u16 {
        match self {
            Self::Hz125 => 125,
            Self::Hz250 => 250,
            Self::Hz500 => 500,
            Self::Hz1000 => 1000,
            Self::Hz2000 => 2000,
            Self::Hz4000 => 4000,
            Self::Hz8000 => 8000,
        }
    }

    pub fn index(self) -> u8 {
        match self {
            Self::Hz125 => 0,
            Self::Hz250 => 1,
            Self::Hz500 => 2,
            Self::Hz1000 => 3,
            Self::Hz2000 => 4,
            Self::Hz4000 => 5,
            Self::Hz8000 => 6,
        }
    }

    pub fn from_index(i: u8) -> Option<Self> {
        Some(match i {
            0 => Self::Hz125,
            1 => Self::Hz250,
            2 => Self::Hz500,
            3 => Self::Hz1000,
            4 => Self::Hz2000,
            5 => Self::Hz4000,
            6 => Self::Hz8000,
            _ => return None,
        })
    }

    pub fn interval_ms(self) -> u8 {
        match self {
            Self::Hz125 => 8,
            Self::Hz250 => 4,
            Self::Hz500 => 2,
            Self::Hz1000 | Self::Hz2000 | Self::Hz4000 | Self::Hz8000 => 1,
        }
    }

    pub fn royuan_code(self) -> u8 {
        match self {
            Self::Hz125 => 8,
            Self::Hz250 => 4,
            Self::Hz500 => 2,
            Self::Hz1000 => 1,
            Self::Hz2000 => 0x84,
            Self::Hz4000 => 0x82,
            Self::Hz8000 => 0x81,
        }
    }

    pub fn from_royuan_code(code: u8) -> Option<Self> {
        Some(match code {
            8 => Self::Hz125,
            4 => Self::Hz250,
            2 => Self::Hz500,
            1 => Self::Hz1000,
            0x84 => Self::Hz2000,
            0x82 => Self::Hz4000,
            0x81 => Self::Hz8000,
            _ => return None,
        })
    }

    pub fn from_interval_ms(ms: u16) -> Option<Self> {
        Some(match ms {
            8 => Self::Hz125,
            4 => Self::Hz250,
            2 => Self::Hz500,
            1 => Self::Hz1000,
            _ => return None,
        })
    }
}

/// Lighting effect, index order as in the original combo box.
pub const LIGHT_MODES: [&str; 12] = [
    "off",
    "static",
    "breathing",
    "neon",
    "color_breathing",
    "static_dpi",
    "breathing_dpi",
    "rainbow_wave",
    "lightning",
    "static_mixed",
    "marquee",
    "marquee_2",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lighting {
    /// Index into [`LIGHT_MODES`].
    pub mode: u8,
    /// 1..=8. Only honoured by the static modes (1 and 9); others send 8.
    pub brightness: u8,
    /// 4..=8 as in the original slider (higher = faster).
    pub speed: u8,
    pub color: Rgb,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerSettings {
    /// "Sleep time" in half-minute units, 1..=60 (0.5 - 30 min).
    pub sleep_half_minutes: u8,
    /// "Deep sleep time" in minutes, 1..=60.
    pub deep_sleep_minutes: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SensorSettings {
    /// Lift-off distance: 0 = 1 mm, 1 = 2 mm.
    pub lift_off: u8,
    pub ripple_control: bool,
    pub angle_snap: bool,
    pub motion_sync: bool,
    /// Key debounce slider value 2..=25 (the original label shows value*2 ms).
    pub debounce: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroEvent {
    /// HID keyboard usage, or a mouse code from [`crate::keys::MOUSE_CODES`].
    pub code: u8,
    /// true = press, false = release.
    pub down: bool,
    /// Delay in ms applied with this event.
    pub delay_ms: u16,
}

/// Playback mode of a macro (options of the original "select macro" dialog).
pub const MACRO_REPEAT_TIMES: u8 = 0;
pub const MACRO_REPEAT_UNTIL_KEY: u8 = 1;
pub const MACRO_REPEAT_WHILE_HELD: u8 = 2;

fn default_kind() -> u8 {
    2
}
fn default_loops() -> u8 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Macro {
    pub name: String,
    /// Number of times to play when `repeat_mode == 0` (byte 7), 1..=255.
    #[serde(alias = "repeat", default = "default_loops")]
    pub loops: u8,
    /// 0 = play `loops` times, 1 = repeat until any key, 2 = repeat while held
    /// (bytes 4..=6, the same value three times).
    #[serde(alias = "flag", default)]
    pub repeat_mode: u8,
    /// Byte 3 (button struct +0x0c). The official app writes 2 according to
    /// community captures; kept configurable.
    #[serde(alias = "mode", default = "default_kind")]
    pub kind: u8,
    pub events: Vec<MacroEvent>,
}

impl Default for Macro {
    fn default() -> Self {
        Self { name: String::new(), loops: 1, repeat_mode: MACRO_REPEAT_TIMES, kind: 2, events: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonBinding {
    pub action: ButtonAction,
    /// Macro body, used when `action` is [`ButtonAction::Macro`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macro_def: Option<Macro>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub dpi: DpiSettings,
    pub polling: PollingRate,
    pub lighting: Lighting,
    /// Lighting mode used while connected over Bluetooth (6 modes). Kept for
    /// parity with the original app; BLE transport is not implemented yet.
    pub ble_light_mode: u8,
    pub power: PowerSettings,
    pub sensor: SensorSettings,
    pub buttons: Vec<ButtonBinding>,
}

/// Default button function ids per slot (table at 0x41d9d0 in the original).
const DEFAULT_BUTTON_FUNCS: [u8; BUTTON_SLOTS] =
    [0x01, 0x02, 0x03, 0x06, 0x07, 0x08, 0x04, 0x05, 0x34, 0, 0, 0, 0, 0, 0, 0, 0x0C, 0x0B];

impl Default for Profile {
    /// Factory defaults, transcribed from the original reset routine (0x415a70).
    fn default() -> Self {
        let stage = |enabled, dpi, color| DpiStage { enabled, dpi, color };
        Self {
            name: "Default".into(),
            dpi: DpiSettings {
                stages: [
                    stage(true, 800, Rgb::new(255, 0, 0)),
                    stage(true, 1200, Rgb::new(0, 255, 0)),
                    stage(true, 1600, Rgb::new(0, 0, 255)),
                    stage(true, 3200, Rgb::new(255, 255, 0)),
                    stage(true, 5600, Rgb::new(0, 255, 255)),
                    stage(true, 26000, Rgb::new(255, 0, 255)),
                    stage(false, 50, Rgb::new(255, 64, 0)),
                    stage(false, 50, Rgb::new(255, 255, 255)),
                ],
                current: 1,
            },
            polling: PollingRate::Hz1000,
            lighting: Lighting { mode: 5, brightness: 8, speed: 6, color: Rgb::new(0, 255, 0) },
            ble_light_mode: 3,
            power: PowerSettings { sleep_half_minutes: 1, deep_sleep_minutes: 10 },
            sensor: SensorSettings {
                lift_off: 0,
                ripple_control: false,
                angle_snap: false,
                motion_sync: true,
                debounce: 4,
            },
            buttons: DEFAULT_BUTTON_FUNCS
                .iter()
                .map(|&id| ButtonBinding { action: ButtonAction::from_func_id(id), macro_def: None })
                .collect(),
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ValidationError {
    #[error("DPI stage {0} out of range for selected mouse model")]
    Dpi(usize),
    #[error("at least one DPI stage must be enabled")]
    NoDpiStage,
    #[error("{0} out of range")]
    Range(&'static str),
    #[error("expected {BUTTON_SLOTS} button bindings")]
    Buttons,
}

impl Profile {
    pub fn validate(&self) -> Result<(), ValidationError> {
        self.validate_for(crate::MouseModel::X6)
    }

    pub fn validate_for(&self, model: crate::MouseModel) -> Result<(), ValidationError> {
        for (i, s) in self.dpi.stages.iter().enumerate() {
            if !model.validate_dpi(s.dpi) {
                return Err(ValidationError::Dpi(i));
            }
        }
        if !self.dpi.stages.iter().any(|s| s.enabled) {
            return Err(ValidationError::NoDpiStage);
        }
        if self.dpi.current as usize >= crate::DPI_STAGES {
            return Err(ValidationError::Range("current DPI stage"));
        }
        let l = &self.lighting;
        if l.mode as usize >= LIGHT_MODES.len() {
            return Err(ValidationError::Range("light mode"));
        }
        if !(1..=8).contains(&l.brightness) {
            return Err(ValidationError::Range("brightness"));
        }
        if !(1..=8).contains(&l.speed) {
            return Err(ValidationError::Range("speed"));
        }
        if !(1..=60).contains(&self.power.sleep_half_minutes) {
            return Err(ValidationError::Range("sleep time"));
        }
        if !(1..=60).contains(&self.power.deep_sleep_minutes) {
            return Err(ValidationError::Range("deep sleep time"));
        }
        if !(1..=25).contains(&self.sensor.debounce) {
            return Err(ValidationError::Range("debounce"));
        }
        if self.sensor.lift_off > 1 {
            return Err(ValidationError::Range("lift-off distance"));
        }
        if self.buttons.len() != BUTTON_SLOTS {
            return Err(ValidationError::Buttons);
        }
        Ok(())
    }
}
