use super::{Device, push_string};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CameraState {
    pub mode: i32,
    #[serde(default)]
    pub toggles: BTreeMap<String, bool>,
    #[serde(default)]
    pub sliders: BTreeMap<String, f32>,
}

impl CameraState {
    pub fn valid(&self) -> bool {
        (0..=6).contains(&self.mode)
            && self.toggles.len() <= 32
            && self
                .toggles
                .keys()
                .all(|key| CameraToggle::from_osc_name(key).is_some())
            && self.sliders.len() <= 32
            && self
                .sliders
                .iter()
                .all(|(key, val)| CameraSlider::from_osc_name(key).is_some() && val.is_finite())
    }

    pub fn approx_eq(&self, other: &Self) -> bool {
        self.mode == other.mode
            && self.toggles == other.toggles
            && self.sliders.len() == other.sliders.len()
            && self
                .sliders
                .iter()
                .zip(other.sliders.iter())
                .all(|((ka, va), (kb, vb))| ka == kb && (va - vb).abs() < 0.01)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CameraAction {
    Close,
    Capture,
    CaptureDelayed,
}

impl CameraAction {
    pub const fn code(self) -> u16 {
        match self {
            Self::Close => 0,
            Self::Capture => 1,
            Self::CaptureDelayed => 2,
        }
    }

    pub const fn from_code(code: u16) -> Option<Self> {
        match code {
            0 => Some(Self::Close),
            1 => Some(Self::Capture),
            2 => Some(Self::CaptureDelayed),
            _ => None,
        }
    }

    pub const fn address(self) -> &'static str {
        match self {
            Self::Close => "/usercamera/Close",
            Self::Capture => "/usercamera/Capture",
            Self::CaptureDelayed => "/usercamera/CaptureDelayed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CameraToggle {
    ShowUiInCamera,
    Lock,
    LocalPlayer,
    RemotePlayer,
    Environment,
    GreenScreen,
    SmoothMovement,
    LookAtMe,
    AutoLevelRoll,
    AutoLevelPitch,
    Flying,
    TriggerTakesPhotos,
    DollyPathsStayVisible,
    CameraEars,
    ShowFocus,
    Streaming,
    RollWhileFlying,
    OrientationIsLandscape,
}

impl CameraToggle {
    pub const fn code(self) -> u16 {
        match self {
            Self::ShowUiInCamera => 0,
            Self::Lock => 1,
            Self::LocalPlayer => 2,
            Self::RemotePlayer => 3,
            Self::Environment => 4,
            Self::GreenScreen => 5,
            Self::SmoothMovement => 6,
            Self::LookAtMe => 7,
            Self::AutoLevelRoll => 8,
            Self::AutoLevelPitch => 9,
            Self::Flying => 10,
            Self::TriggerTakesPhotos => 11,
            Self::DollyPathsStayVisible => 12,
            Self::CameraEars => 13,
            Self::ShowFocus => 14,
            Self::Streaming => 15,
            Self::RollWhileFlying => 16,
            Self::OrientationIsLandscape => 17,
        }
    }

    pub const fn from_code(code: u16) -> Option<Self> {
        match code {
            0 => Some(Self::ShowUiInCamera),
            1 => Some(Self::Lock),
            2 => Some(Self::LocalPlayer),
            3 => Some(Self::RemotePlayer),
            4 => Some(Self::Environment),
            5 => Some(Self::GreenScreen),
            6 => Some(Self::SmoothMovement),
            7 => Some(Self::LookAtMe),
            8 => Some(Self::AutoLevelRoll),
            9 => Some(Self::AutoLevelPitch),
            10 => Some(Self::Flying),
            11 => Some(Self::TriggerTakesPhotos),
            12 => Some(Self::DollyPathsStayVisible),
            13 => Some(Self::CameraEars),
            14 => Some(Self::ShowFocus),
            15 => Some(Self::Streaming),
            16 => Some(Self::RollWhileFlying),
            17 => Some(Self::OrientationIsLandscape),
            _ => None,
        }
    }

    pub const fn osc_name(self) -> &'static str {
        match self {
            Self::ShowUiInCamera => "ShowUIInCamera",
            Self::Lock => "Lock",
            Self::LocalPlayer => "LocalPlayer",
            Self::RemotePlayer => "RemotePlayer",
            Self::Environment => "Environment",
            Self::GreenScreen => "GreenScreen",
            Self::SmoothMovement => "SmoothMovement",
            Self::LookAtMe => "LookAtMe",
            Self::AutoLevelRoll => "AutoLevelRoll",
            Self::AutoLevelPitch => "AutoLevelPitch",
            Self::Flying => "Flying",
            Self::TriggerTakesPhotos => "TriggerTakesPhotos",
            Self::DollyPathsStayVisible => "DollyPathsStayVisible",
            Self::CameraEars => "CameraEars",
            Self::ShowFocus => "ShowFocus",
            Self::Streaming => "Streaming",
            Self::RollWhileFlying => "RollWhileFlying",
            Self::OrientationIsLandscape => "OrientationIsLandscape",
        }
    }

    pub fn from_osc_name(name: &str) -> Option<Self> {
        match name {
            "ShowUIInCamera" => Some(Self::ShowUiInCamera),
            "Lock" => Some(Self::Lock),
            "LocalPlayer" => Some(Self::LocalPlayer),
            "RemotePlayer" => Some(Self::RemotePlayer),
            "Environment" => Some(Self::Environment),
            "GreenScreen" => Some(Self::GreenScreen),
            "SmoothMovement" => Some(Self::SmoothMovement),
            "LookAtMe" => Some(Self::LookAtMe),
            "AutoLevelRoll" => Some(Self::AutoLevelRoll),
            "AutoLevelPitch" => Some(Self::AutoLevelPitch),
            "Flying" => Some(Self::Flying),
            "TriggerTakesPhotos" => Some(Self::TriggerTakesPhotos),
            "DollyPathsStayVisible" => Some(Self::DollyPathsStayVisible),
            "CameraEars" => Some(Self::CameraEars),
            "ShowFocus" => Some(Self::ShowFocus),
            "Streaming" => Some(Self::Streaming),
            "RollWhileFlying" => Some(Self::RollWhileFlying),
            "OrientationIsLandscape" => Some(Self::OrientationIsLandscape),
            _ => None,
        }
    }

    pub const fn address(self) -> &'static str {
        match self {
            Self::ShowUiInCamera => "/usercamera/ShowUIInCamera",
            Self::Lock => "/usercamera/Lock",
            Self::LocalPlayer => "/usercamera/LocalPlayer",
            Self::RemotePlayer => "/usercamera/RemotePlayer",
            Self::Environment => "/usercamera/Environment",
            Self::GreenScreen => "/usercamera/GreenScreen",
            Self::SmoothMovement => "/usercamera/SmoothMovement",
            Self::LookAtMe => "/usercamera/LookAtMe",
            Self::AutoLevelRoll => "/usercamera/AutoLevelRoll",
            Self::AutoLevelPitch => "/usercamera/AutoLevelPitch",
            Self::Flying => "/usercamera/Flying",
            Self::TriggerTakesPhotos => "/usercamera/TriggerTakesPhotos",
            Self::DollyPathsStayVisible => "/usercamera/DollyPathsStayVisible",
            Self::CameraEars => "/usercamera/CameraEars",
            Self::ShowFocus => "/usercamera/ShowFocus",
            Self::Streaming => "/usercamera/Streaming",
            Self::RollWhileFlying => "/usercamera/RollWhileFlying",
            Self::OrientationIsLandscape => "/usercamera/OrientationIsLandscape",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CameraSlider {
    Zoom,
    Exposure,
    FocalDistance,
    Aperture,
    SmoothingStrength,
    FlySpeed,
    TurnSpeed,
    LookAtMeXOffset,
    LookAtMeYOffset,
    Hue,
    Saturation,
    Lightness,
    PhotoRate,
    Duration,
}

impl CameraSlider {
    pub const fn code(self) -> u16 {
        match self {
            Self::Zoom => 0,
            Self::Exposure => 1,
            Self::FocalDistance => 2,
            Self::Aperture => 3,
            Self::SmoothingStrength => 4,
            Self::FlySpeed => 5,
            Self::TurnSpeed => 6,
            Self::LookAtMeXOffset => 7,
            Self::LookAtMeYOffset => 8,
            Self::Hue => 9,
            Self::Saturation => 10,
            Self::Lightness => 11,
            Self::PhotoRate => 12,
            Self::Duration => 13,
        }
    }

    pub const fn from_code(code: u16) -> Option<Self> {
        match code {
            0 => Some(Self::Zoom),
            1 => Some(Self::Exposure),
            2 => Some(Self::FocalDistance),
            3 => Some(Self::Aperture),
            4 => Some(Self::SmoothingStrength),
            5 => Some(Self::FlySpeed),
            6 => Some(Self::TurnSpeed),
            7 => Some(Self::LookAtMeXOffset),
            8 => Some(Self::LookAtMeYOffset),
            9 => Some(Self::Hue),
            10 => Some(Self::Saturation),
            11 => Some(Self::Lightness),
            12 => Some(Self::PhotoRate),
            13 => Some(Self::Duration),
            _ => None,
        }
    }

    pub const fn osc_name(self) -> &'static str {
        match self {
            Self::Zoom => "Zoom",
            Self::Exposure => "Exposure",
            Self::FocalDistance => "FocalDistance",
            Self::Aperture => "Aperture",
            Self::SmoothingStrength => "SmoothingStrength",
            Self::FlySpeed => "FlySpeed",
            Self::TurnSpeed => "TurnSpeed",
            Self::LookAtMeXOffset => "LookAtMeXOffset",
            Self::LookAtMeYOffset => "LookAtMeYOffset",
            Self::Hue => "Hue",
            Self::Saturation => "Saturation",
            Self::Lightness => "Lightness",
            Self::PhotoRate => "PhotoRate",
            Self::Duration => "Duration",
        }
    }

    pub fn from_osc_name(name: &str) -> Option<Self> {
        match name {
            "Zoom" => Some(Self::Zoom),
            "Exposure" => Some(Self::Exposure),
            "FocalDistance" => Some(Self::FocalDistance),
            "Aperture" => Some(Self::Aperture),
            "SmoothingStrength" => Some(Self::SmoothingStrength),
            "FlySpeed" => Some(Self::FlySpeed),
            "TurnSpeed" => Some(Self::TurnSpeed),
            "LookAtMeXOffset" => Some(Self::LookAtMeXOffset),
            "LookAtMeYOffset" => Some(Self::LookAtMeYOffset),
            "Hue" => Some(Self::Hue),
            "Saturation" => Some(Self::Saturation),
            "Lightness" => Some(Self::Lightness),
            "PhotoRate" => Some(Self::PhotoRate),
            "Duration" => Some(Self::Duration),
            _ => None,
        }
    }

    pub const fn bounds(self) -> (f32, f32) {
        match self {
            Self::Zoom => (20.0, 150.0),
            Self::Exposure => (-10.0, 4.0),
            Self::FocalDistance => (0.0, 10.0),
            Self::Aperture => (1.4, 32.0),
            Self::SmoothingStrength => (0.1, 10.0),
            Self::FlySpeed => (0.1, 15.0),
            Self::TurnSpeed => (0.1, 5.0),
            Self::LookAtMeXOffset | Self::LookAtMeYOffset => (-25.0, 25.0),
            Self::Hue => (0.0, 360.0),
            Self::Saturation | Self::Lightness => (0.0, 100.0),
            Self::PhotoRate => (0.1, 2.0),
            Self::Duration => (0.1, 60.0),
        }
    }

    pub const fn address(self) -> &'static str {
        match self {
            Self::Zoom => "/usercamera/Zoom",
            Self::Exposure => "/usercamera/Exposure",
            Self::FocalDistance => "/usercamera/FocalDistance",
            Self::Aperture => "/usercamera/Aperture",
            Self::SmoothingStrength => "/usercamera/SmoothingStrength",
            Self::FlySpeed => "/usercamera/FlySpeed",
            Self::TurnSpeed => "/usercamera/TurnSpeed",
            Self::LookAtMeXOffset => "/usercamera/LookAtMeXOffset",
            Self::LookAtMeYOffset => "/usercamera/LookAtMeYOffset",
            Self::Hue => "/usercamera/Hue",
            Self::Saturation => "/usercamera/Saturation",
            Self::Lightness => "/usercamera/Lightness",
            Self::PhotoRate => "/usercamera/PhotoRate",
            Self::Duration => "/usercamera/Duration",
        }
    }
}

impl Device {
    pub fn set_camera_mode(&self, mode: i32) -> Result<(), &'static str> {
        if !(0..=6).contains(&mode) {
            return Err("Invalid camera mode.");
        }
        let mut bytes = Vec::with_capacity(32);
        push_string(&mut bytes, "/usercamera/Mode");
        push_string(&mut bytes, ",i");
        bytes.extend_from_slice(&mode.to_be_bytes());
        self.send(&bytes)
    }

    pub fn trigger_camera_action(&self, action: CameraAction) -> Result<(), &'static str> {
        let mut bytes = Vec::with_capacity(36);
        push_string(&mut bytes, action.address());
        push_string(&mut bytes, ",");
        self.send(&bytes)
    }

    pub fn set_camera_toggle(
        &self,
        toggle: CameraToggle,
        enabled: bool,
    ) -> Result<(), &'static str> {
        let mut bytes = Vec::with_capacity(48);
        push_string(&mut bytes, toggle.address());
        push_string(&mut bytes, if enabled { ",T" } else { ",F" });
        self.send(&bytes)
    }

    pub fn set_camera_slider(&self, slider: CameraSlider, value: f32) -> Result<(), &'static str> {
        if !value.is_finite() {
            return Err("Invalid camera value.");
        }
        let (min, max) = slider.bounds();
        let clamped = value.clamp(min, max);
        let mut bytes = Vec::with_capacity(48);
        push_string(&mut bytes, slider.address());
        push_string(&mut bytes, ",f");
        bytes.extend_from_slice(&clamped.to_be_bytes());
        self.send(&bytes)
    }

    pub fn set_dolly_play(&self, play: bool) -> Result<(), &'static str> {
        let mut bytes = Vec::with_capacity(24);
        push_string(&mut bytes, "/dolly/Play");
        push_string(&mut bytes, if play { ",T" } else { ",F" });
        self.send(&bytes)
    }

    pub fn play_dolly_delayed(&self, seconds: f32) -> Result<(), &'static str> {
        if !seconds.is_finite() {
            return Err("Invalid dolly delay.");
        }
        let clamped = seconds.clamp(0.0, 60.0);
        let mut bytes = Vec::with_capacity(32);
        push_string(&mut bytes, "/dolly/PlayDelayed");
        push_string(&mut bytes, ",f");
        bytes.extend_from_slice(&clamped.to_be_bytes());
        self.send(&bytes)
    }
}
