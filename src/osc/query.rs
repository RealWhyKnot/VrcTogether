use super::{
    CameraSlider, CameraState, CameraToggle, DEFAULT_MAX_EYE_HEIGHT, DEFAULT_MIN_EYE_HEIGHT,
    HeightState, MAX_EYE_HEIGHT, MIN_EYE_HEIGHT, PREFIX, ParamValue, UNREADABLE, valid_toggle,
};
use crate::links::AvatarId;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub(super) struct Node {
    #[serde(rename = "FULL_PATH", default)]
    pub path: String,
    #[serde(rename = "CONTENTS")]
    pub children: Option<BTreeMap<String, Self>>,
    #[serde(rename = "TYPE")]
    kind: Option<String>,
    #[serde(rename = "ACCESS")]
    access: Option<u8>,
    #[serde(rename = "VALUE")]
    value: Option<Vec<Value>>,
}

impl Node {
    fn scalar(&self) -> Option<&Value> {
        let [value] = self.value.as_deref()? else {
            return None;
        };
        Some(value)
    }

    pub fn avatar_id(&self) -> Option<AvatarId> {
        if self.path != "/avatar/change" {
            return None;
        }
        AvatarId::parse(self.scalar()?.as_str()?)
    }

    pub fn collect(
        &self,
        toggles: &mut BTreeMap<String, bool>,
        params: &mut BTreeMap<String, ParamValue>,
        metrics: &mut HeightMetrics,
    ) -> Result<(), &'static str> {
        if let Some(name) = self.path.strip_prefix(PREFIX)
            && let Some(scalar) = self.scalar()
        {
            match name {
                "EyeHeightAsMeters" => {
                    if let Some(v) = float_val(scalar)
                        && v > 0.0
                    {
                        metrics.eye_height_param = Some(v);
                    }
                }
                "ScaleFactor" => {
                    if let Some(v) = float_val(scalar)
                        && v > 0.001
                    {
                        metrics.scale_factor = Some(v);
                    }
                }
                _ => {}
            }
        }
        if self.access == Some(3)
            && let Some(name) = self
                .path
                .strip_prefix(PREFIX)
                .filter(|name| valid_toggle(name))
            && let Some(scalar) = self.scalar()
        {
            match self.kind.as_deref() {
                Some("T" | "F") => {
                    if let Some(value) = boolean(scalar)
                        && (toggles.len() >= 8192
                            || toggles.insert(name.into(), value).is_some()
                            || params.len() >= 8192
                            || params
                                .insert(name.into(), ParamValue::Bool(value))
                                .is_some())
                    {
                        return Err(UNREADABLE);
                    }
                }
                Some("i") => {
                    if let Some(value) = integer(scalar)
                        && (params.len() >= 8192
                            || params.insert(name.into(), ParamValue::Int(value)).is_some())
                    {
                        return Err(UNREADABLE);
                    }
                }
                Some("f") => {
                    if let Some(value) = float_val(scalar)
                        && (params.len() >= 8192
                            || params
                                .insert(name.into(), ParamValue::Float(value))
                                .is_some())
                    {
                        return Err(UNREADABLE);
                    }
                }
                _ => {}
            }
        }
        if let Some(children) = &self.children {
            for child in children.values() {
                child.collect(toggles, params, metrics)?;
            }
        }
        Ok(())
    }

    pub fn collect_camera(&self, out: &mut CameraState) {
        if let Some(name) = self.path.strip_prefix("/usercamera/")
            && let Some(scalar) = self.scalar()
        {
            if name == "Mode" {
                if let Some(mode) = integer(scalar)
                    && (0..=6).contains(&mode)
                {
                    out.mode = mode;
                }
            } else if let Some(toggle) = CameraToggle::from_osc_name(name) {
                if let Some(v) = boolean(scalar) {
                    out.toggles.insert(toggle.osc_name().into(), v);
                }
            } else if let Some(slider) = CameraSlider::from_osc_name(name)
                && let Some(v) = float_val(scalar)
            {
                out.sliders.insert(slider.osc_name().into(), v);
            }
        }
        if let Some(children) = &self.children {
            for child in children.values() {
                child.collect_camera(out);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct HeightMetrics {
    eye_height_node: Option<f32>,
    eye_height_param: Option<f32>,
    scale_factor: Option<f32>,
    min: Option<f32>,
    max: Option<f32>,
    allowed: Option<bool>,
}

impl HeightMetrics {
    pub fn read_avatar_children(&mut self, nodes: &BTreeMap<String, Node>) {
        if let Some(v) = nodes
            .get("eyeheight")
            .and_then(Node::scalar)
            .and_then(float_val)
            .filter(|v| *v > 0.0)
        {
            self.eye_height_node = Some(v);
        }
        if let Some(v) = nodes
            .get("eyeheightmin")
            .and_then(Node::scalar)
            .and_then(float_val)
            .filter(|v| *v >= 0.01)
        {
            self.min = Some(v);
        }
        if let Some(v) = nodes
            .get("eyeheightmax")
            .and_then(Node::scalar)
            .and_then(float_val)
            .filter(|v| *v >= 0.01)
        {
            self.max = Some(v);
        }
        if let Some(v) = nodes
            .get("eyeheightscalingallowed")
            .and_then(Node::scalar)
            .and_then(boolean)
        {
            self.allowed = Some(v);
        }
    }

    pub fn build(self) -> Option<HeightState> {
        let current = self.eye_height_node.or(self.eye_height_param)?;
        if !(0.01..=10_000.0).contains(&current) {
            return None;
        }
        let min = self
            .min
            .unwrap_or(DEFAULT_MIN_EYE_HEIGHT)
            .clamp(0.01, 10_000.0);
        let max = self
            .max
            .unwrap_or(DEFAULT_MAX_EYE_HEIGHT)
            .clamp(min, 10_000.0);
        let default_height = self.scale_factor.map_or(current, |sf| {
            (current / sf).clamp(MIN_EYE_HEIGHT, MAX_EYE_HEIGHT)
        });
        let state = HeightState {
            current,
            min,
            max,
            default_height,
            allowed: self.allowed.unwrap_or(true),
        };
        state.valid().then_some(state)
    }
}

fn boolean(value: &Value) -> Option<bool> {
    match value.as_bool() {
        Some(v) => Some(v),
        None => match value.as_u64()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
    }
}

fn integer(value: &Value) -> Option<i32> {
    if let Some(v) = value.as_i64() {
        return i32::try_from(v).ok();
    }
    if let Some(v) = value.as_u64() {
        return i32::try_from(v).ok();
    }
    None
}

fn float_val(value: &Value) -> Option<f32> {
    serde_json::from_value::<f32>(value.clone())
        .ok()
        .filter(|v| v.is_finite())
}
