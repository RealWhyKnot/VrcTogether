use super::{Device, push_string};
use crate::config::is_unsafe_text_char;
use serde::{Deserialize, Serialize};

pub const MIN_EYE_HEIGHT: f32 = 0.1;
pub const MAX_EYE_HEIGHT: f32 = 100.0;
pub const DEFAULT_MIN_EYE_HEIGHT: f32 = 0.2;
pub const DEFAULT_MAX_EYE_HEIGHT: f32 = 5.0;
pub const DEFAULT_EYE_HEIGHT: f32 = 1.6;
pub const MAX_CHATBOX_CHARS: usize = 144;
pub const MAX_CHATBOX_LINES: usize = 9;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatboxMessage {
    pub text: String,
    pub immediate: bool,
    pub sound: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HeightState {
    pub current: f32,
    pub min: f32,
    pub max: f32,
    pub default_height: f32,
    pub allowed: bool,
}

impl HeightState {
    pub const fn fallback() -> Self {
        Self {
            current: DEFAULT_EYE_HEIGHT,
            min: DEFAULT_MIN_EYE_HEIGHT,
            max: DEFAULT_MAX_EYE_HEIGHT,
            default_height: DEFAULT_EYE_HEIGHT,
            allowed: true,
        }
    }

    pub fn valid(&self) -> bool {
        self.current.is_finite()
            && self.min.is_finite()
            && self.max.is_finite()
            && self.default_height.is_finite()
            && self.min >= 0.01
            && self.max >= self.min
            && self.max <= 10_000.0
            && self.current > 0.0
            && self.current <= 10_000.0
            && self.default_height > 0.0
            && self.default_height <= 10_000.0
    }

    pub fn approx_eq(&self, other: &Self) -> bool {
        self.allowed == other.allowed
            && (self.current - other.current).abs() < 0.005
            && (self.min - other.min).abs() < 0.005
            && (self.max - other.max).abs() < 0.005
            && (self.default_height - other.default_height).abs() < 0.005
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InputAxis {
    Vertical,
    Horizontal,
    LookHorizontal,
    UseAxisRight,
    GrabAxisRight,
    MoveHoldFB,
    SpinHoldCwCcw,
    SpinHoldUD,
    SpinHoldLR,
}

impl InputAxis {
    pub const fn code(self) -> u16 {
        match self {
            Self::Vertical => 0,
            Self::Horizontal => 1,
            Self::LookHorizontal => 2,
            Self::UseAxisRight => 3,
            Self::GrabAxisRight => 4,
            Self::MoveHoldFB => 5,
            Self::SpinHoldCwCcw => 6,
            Self::SpinHoldUD => 7,
            Self::SpinHoldLR => 8,
        }
    }

    pub const fn from_code(code: u16) -> Option<Self> {
        match code {
            0 => Some(Self::Vertical),
            1 => Some(Self::Horizontal),
            2 => Some(Self::LookHorizontal),
            3 => Some(Self::UseAxisRight),
            4 => Some(Self::GrabAxisRight),
            5 => Some(Self::MoveHoldFB),
            6 => Some(Self::SpinHoldCwCcw),
            7 => Some(Self::SpinHoldUD),
            8 => Some(Self::SpinHoldLR),
            _ => None,
        }
    }

    pub const fn address(self) -> &'static str {
        match self {
            Self::Vertical => "/input/Vertical",
            Self::Horizontal => "/input/Horizontal",
            Self::LookHorizontal => "/input/LookHorizontal",
            Self::UseAxisRight => "/input/UseAxisRight",
            Self::GrabAxisRight => "/input/GrabAxisRight",
            Self::MoveHoldFB => "/input/MoveHoldFB",
            Self::SpinHoldCwCcw => "/input/SpinHoldCwCcw",
            Self::SpinHoldUD => "/input/SpinHoldUD",
            Self::SpinHoldLR => "/input/SpinHoldLR",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InputButton {
    Jump,
    Run,
    ComfortLeft,
    ComfortRight,
    LookLeft,
    LookRight,
    UseRight,
    UseLeft,
    GrabRight,
    GrabLeft,
    DropRight,
    DropLeft,
    QuickMenuToggleLeft,
    QuickMenuToggleRight,
    Voice,
}

impl InputButton {
    pub const fn code(self) -> u16 {
        match self {
            Self::Jump => 0,
            Self::Run => 1,
            Self::ComfortLeft => 2,
            Self::ComfortRight => 3,
            Self::LookLeft => 4,
            Self::LookRight => 5,
            Self::UseRight => 6,
            Self::UseLeft => 7,
            Self::GrabRight => 8,
            Self::GrabLeft => 9,
            Self::DropRight => 10,
            Self::DropLeft => 11,
            Self::QuickMenuToggleLeft => 12,
            Self::QuickMenuToggleRight => 13,
            Self::Voice => 14,
        }
    }

    pub const fn from_code(code: u16) -> Option<Self> {
        match code {
            0 => Some(Self::Jump),
            1 => Some(Self::Run),
            2 => Some(Self::ComfortLeft),
            3 => Some(Self::ComfortRight),
            4 => Some(Self::LookLeft),
            5 => Some(Self::LookRight),
            6 => Some(Self::UseRight),
            7 => Some(Self::UseLeft),
            8 => Some(Self::GrabRight),
            9 => Some(Self::GrabLeft),
            10 => Some(Self::DropRight),
            11 => Some(Self::DropLeft),
            12 => Some(Self::QuickMenuToggleLeft),
            13 => Some(Self::QuickMenuToggleRight),
            14 => Some(Self::Voice),
            _ => None,
        }
    }

    pub const fn is_voice(self) -> bool {
        matches!(self, Self::Voice)
    }

    pub const fn address(self) -> &'static str {
        match self {
            Self::Jump => "/input/Jump",
            Self::Run => "/input/Run",
            Self::ComfortLeft => "/input/ComfortLeft",
            Self::ComfortRight => "/input/ComfortRight",
            Self::LookLeft => "/input/LookLeft",
            Self::LookRight => "/input/LookRight",
            Self::UseRight => "/input/UseRight",
            Self::UseLeft => "/input/UseLeft",
            Self::GrabRight => "/input/GrabRight",
            Self::GrabLeft => "/input/GrabLeft",
            Self::DropRight => "/input/DropRight",
            Self::DropLeft => "/input/DropLeft",
            Self::QuickMenuToggleLeft => "/input/QuickMenuToggleLeft",
            Self::QuickMenuToggleRight => "/input/QuickMenuToggleRight",
            Self::Voice => "/input/Voice",
        }
    }
}

pub fn sanitize_chatbox(input: &str) -> String {
    let mut out = String::new();
    let mut chars = 0usize;
    let mut lines = 1usize;
    let mut prev_cr = false;
    for ch in input.chars() {
        if chars >= MAX_CHATBOX_CHARS {
            break;
        }
        if ch == '\r' {
            if lines < MAX_CHATBOX_LINES {
                out.push('\n');
                chars += 1;
                lines += 1;
            }
            prev_cr = true;
            continue;
        }
        if ch == '\n' {
            if !prev_cr && lines < MAX_CHATBOX_LINES {
                out.push('\n');
                chars += 1;
                lines += 1;
            }
            prev_cr = false;
            continue;
        }
        prev_cr = false;
        if is_unsafe_text_char(ch) {
            continue;
        }
        out.push(ch);
        chars += 1;
    }
    out.trim_end_matches([' ', '\t', '\n']).to_owned()
}

impl Device {
    pub fn set_eye_height(&self, meters: f32) -> Result<(), &'static str> {
        if !meters.is_finite() || !(MIN_EYE_HEIGHT..=MAX_EYE_HEIGHT).contains(&meters) {
            return Err("Height out of range.");
        }
        let mut bytes = Vec::with_capacity(32);
        push_string(&mut bytes, "/avatar/eyeheight");
        push_string(&mut bytes, ",f");
        bytes.extend_from_slice(&meters.to_be_bytes());
        self.send(&bytes)
    }

    pub fn send_chatbox(&self, message: &ChatboxMessage) -> Result<(), &'static str> {
        let clean = sanitize_chatbox(&message.text);
        let tag = match (message.immediate, message.sound) {
            (true, true) => ",sTT",
            (true, false) => ",sTF",
            (false, true) => ",sFT",
            (false, false) => ",sFF",
        };
        let mut bytes = Vec::with_capacity(clean.len() + 32);
        push_string(&mut bytes, "/chatbox/input");
        push_string(&mut bytes, tag);
        push_string(&mut bytes, &clean);
        self.send(&bytes)
    }

    pub fn set_chatbox_typing(&self, typing: bool) -> Result<(), &'static str> {
        let mut bytes = Vec::with_capacity(28);
        push_string(&mut bytes, "/chatbox/typing");
        push_string(&mut bytes, if typing { ",T" } else { ",F" });
        self.send(&bytes)
    }

    pub fn set_input_axis(&self, axis: InputAxis, value: f32) -> Result<(), &'static str> {
        if !value.is_finite() {
            return Err("Invalid input value.");
        }
        let clamped = value.clamp(-1.0, 1.0);
        let mut bytes = Vec::with_capacity(36);
        push_string(&mut bytes, axis.address());
        push_string(&mut bytes, ",f");
        bytes.extend_from_slice(&clamped.to_be_bytes());
        self.send(&bytes)
    }

    pub fn set_input_button(&self, button: InputButton, pressed: bool) -> Result<(), &'static str> {
        let mut bytes = Vec::with_capacity(36);
        push_string(&mut bytes, button.address());
        push_string(&mut bytes, ",i");
        bytes.extend_from_slice(&i32::from(pressed).to_be_bytes());
        self.send(&bytes)
    }
}
