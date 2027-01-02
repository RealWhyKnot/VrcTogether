use super::{
    protocol::{Action, Grant, INVALID, Menu, Result},
    transport::Channel,
};
use std::time::Duration;
use uuid::Uuid;
use vrctogether::{
    config::sanitize_text,
    links::{AvatarId, Launch},
    osc::{
        CameraAction, CameraSlider, CameraToggle, ChatboxMessage, InputAxis, InputButton,
        MAX_EYE_HEIGHT, MIN_EYE_HEIGHT, ParamValue, sanitize_chatbox,
    },
};

pub(super) enum Change {
    Set(bool),
    SetParam(ParamValue),
    Wear,
    Preview,
    MenuIcon,
    AddPublic(AvatarId),
    RestoreLook,
    ApplyLook,
    SaveLook(String),
    DeleteLook,
    PushHome(Launch, String),
    PushRoom(Launch, String),
    SetHeight(f32),
    SendChatbox(ChatboxMessage),
    SetChatboxTyping(bool),
    SetInputAxis(InputAxis, f32),
    SetInputButton(InputButton, bool),
    SetCameraMode(i32),
    TriggerCameraAction(CameraAction),
    SetCameraToggle(CameraToggle, bool),
    SetCameraSlider(CameraSlider, f32),
    SetDollyPlay(bool),
    PlayDollyDelayed(f32),
}

const MAX_CHUNKED_BYTES: usize = 640;

fn encode_chunked(kind: u8, payload: &[u8]) -> Result<Vec<[u8; 19]>> {
    if payload.is_empty() || payload.len() > MAX_CHUNKED_BYTES {
        return Err(INVALID.into());
    }
    payload
        .chunks(16)
        .enumerate()
        .map(|(idx, chunk)| {
            let mut frame = [0u8; 19];
            frame[..chunk.len()].copy_from_slice(chunk);
            frame[16] = kind;
            let seq = u16::try_from(idx).map_err(|_| INVALID)?;
            frame[17..19].copy_from_slice(&seq.to_be_bytes());
            Ok(frame)
        })
        .collect()
}

async fn receive_non_heartbeat(channel: &mut Channel, limit: Duration) -> Result<Vec<u8>> {
    let deadline = tokio::time::Instant::now() + limit;
    loop {
        let frame = tokio::time::timeout_at(deadline, channel.receive())
            .await
            .map_err(|_| INVALID)??;
        if frame != [0] {
            return Ok(frame);
        }
    }
}

async fn read_chunked(channel: &mut Channel, kind: u8, byte_len: usize) -> Result<Vec<u8>> {
    if byte_len == 0 || byte_len > MAX_CHUNKED_BYTES {
        return Err(INVALID.into());
    }
    let mut out = Vec::with_capacity(byte_len);
    for idx in 0..byte_len.div_ceil(16) {
        let tail = receive_non_heartbeat(channel, Duration::from_secs(4)).await?;
        let [body @ .., k, hi, lo] = tail.as_slice() else {
            return Err(INVALID.into());
        };
        if *k != kind || body.len() != 16 || usize::from(u16::from_be_bytes([*hi, *lo])) != idx {
            return Err(INVALID.into());
        }
        let take = (byte_len - out.len()).min(16);
        out.extend_from_slice(&body[..take]);
    }
    Ok(out)
}

fn encode_link_payload(link: &Launch, name: &str) -> Result<Vec<u8>> {
    let text = format!("{}\n{}", link.location(), sanitize_text(name, 60));
    let bytes = text.into_bytes();
    (bytes.len() <= MAX_CHUNKED_BYTES)
        .then_some(bytes)
        .ok_or_else(|| INVALID.into())
}

fn decode_link_payload(bytes: &[u8]) -> Result<(Launch, String)> {
    let text = std::str::from_utf8(bytes).map_err(|_| INVALID)?;
    let (loc, name) = text.split_once('\n').unwrap_or((text, ""));
    let link = Launch::from_location(loc.trim()).ok_or(INVALID)?;
    Ok((link, sanitize_text(name, 80)))
}

fn encode_chatbox_payload(msg: &ChatboxMessage) -> Result<Vec<u8>> {
    let clean = sanitize_chatbox(&msg.text);
    let flags = u8::from(msg.immediate) | (u8::from(msg.sound) << 1);
    let mut bytes = Vec::with_capacity(1 + clean.len());
    bytes.push(flags);
    bytes.extend_from_slice(clean.as_bytes());
    (bytes.len() <= MAX_CHUNKED_BYTES)
        .then_some(bytes)
        .ok_or_else(|| INVALID.into())
}

fn decode_chatbox_payload(bytes: &[u8]) -> Result<ChatboxMessage> {
    let (&flags, rest) = bytes.split_first().ok_or(INVALID)?;
    let text = std::str::from_utf8(rest).map_err(|_| INVALID)?;
    Ok(ChatboxMessage {
        text: sanitize_chatbox(text),
        immediate: (flags & 1) != 0,
        sound: (flags & 2) != 0,
    })
}

async fn read_float_tail(channel: &mut Channel, expected_slot: u16) -> Result<f32> {
    let tail = receive_non_heartbeat(channel, Duration::from_secs(2)).await?;
    let [a, b, c, d, pad @ .., 21, hi2, lo2] = tail.as_slice() else {
        return Err(INVALID.into());
    };
    if pad != [0; 12] || u16::from_be_bytes([*hi2, *lo2]) != expected_slot {
        return Err(INVALID.into());
    }
    let value = f32::from_be_bytes([*a, *b, *c, *d]);
    value
        .is_finite()
        .then_some(value)
        .ok_or_else(|| INVALID.into())
}

async fn send_float_tail(channel: &mut Channel, slot: u16, value: f32) -> Result<()> {
    let mut tail = [0u8; 19];
    tail[..4].copy_from_slice(&value.to_be_bytes());
    tail[16] = 21;
    tail[17..19].copy_from_slice(&slot.to_be_bytes());
    channel.send(&tail).await?;
    Ok(())
}

pub(super) struct Request {
    pub grant: Grant,
    pub slot: u16,
    pub change: Change,
}

impl Request {
    fn encode(&self) -> [u8; 19] {
        let mut bytes = [0; 19];
        bytes[..16].copy_from_slice(&self.grant);
        bytes[16] = match self.change {
            Change::Set(enabled) => u8::from(enabled),
            Change::Wear => 2,
            Change::Preview => 3,
            Change::AddPublic(_) => 4,
            Change::SetParam(ParamValue::Bool(enabled)) => 6 + u8::from(enabled),
            Change::SetParam(ParamValue::Int(_)) => 8,
            Change::SetParam(ParamValue::Float(_)) => 9,
            Change::MenuIcon => 10,
            Change::RestoreLook => 12,
            Change::ApplyLook => 13,
            Change::SaveLook(_) => 14,
            Change::DeleteLook => 16,
            Change::PushHome(_, _) => 17,
            Change::PushRoom(_, _) => 18,
            Change::SetHeight(_) => 20,
            Change::SendChatbox(_) => 22,
            Change::SetChatboxTyping(_) => 24,
            Change::SetInputAxis(_, _) => 25,
            Change::SetInputButton(_, _) => 26,
            Change::SetCameraMode(_) => 27,
            Change::TriggerCameraAction(_) => 28,
            Change::SetCameraToggle(_, _) => 29,
            Change::SetCameraSlider(_, _) => 30,
            Change::SetDollyPlay(_) => 31,
            Change::PlayDollyDelayed(_) => 32,
        };
        bytes[17..19].copy_from_slice(&self.slot.to_be_bytes());
        bytes
    }

    pub async fn read(bytes: &[u8], channel: &mut Channel) -> Result<Self> {
        let [grant @ .., kind, hi, lo] = bytes else {
            return Err(INVALID.into());
        };
        let grant = grant.try_into().map_err(|_| INVALID)?;
        let slot = u16::from_be_bytes([*hi, *lo]);
        let change = match kind {
            0 | 1 => Change::Set(*kind == 1),
            2 => Change::Wear,
            3 => Change::Preview,
            6 | 7 => Change::SetParam(ParamValue::Bool(*kind == 7)),
            8 | 9 => {
                let tail = receive_non_heartbeat(channel, Duration::from_secs(2)).await?;
                let [a, b, c, d, pad @ .., 11, hi2, lo2] = tail.as_slice() else {
                    return Err(INVALID.into());
                };
                if *hi2 != *hi || *lo2 != *lo || pad != [0; 12] {
                    return Err(INVALID.into());
                }
                let raw = [*a, *b, *c, *d];
                if *kind == 8 {
                    Change::SetParam(ParamValue::Int(i32::from_be_bytes(raw)))
                } else {
                    let v = f32::from_be_bytes(raw);
                    if !v.is_finite() {
                        return Err(INVALID.into());
                    }
                    Change::SetParam(ParamValue::Float(v))
                }
            }
            10 => Change::MenuIcon,
            4 if slot == 0 => {
                let tail = receive_non_heartbeat(channel, Duration::from_secs(2)).await?;
                let [raw @ .., 5, 0, 0] = tail.as_slice() else {
                    return Err(INVALID.into());
                };
                let uuid = Uuid::from_slice(raw).map_err(|_| INVALID)?;
                Change::AddPublic(AvatarId::parse(&format!("avtr_{uuid}")).ok_or(INVALID)?)
            }
            12 => Change::RestoreLook,
            13 => Change::ApplyLook,
            14 => {
                let raw = read_chunked(channel, 15, usize::from(slot)).await?;
                let name = sanitize_text(std::str::from_utf8(&raw).map_err(|_| INVALID)?, 40);
                if name.is_empty() {
                    return Err(INVALID.into());
                }
                Change::SaveLook(name)
            }
            16 => Change::DeleteLook,
            17 => {
                let raw = read_chunked(channel, 19, usize::from(slot)).await?;
                let (link, name) = decode_link_payload(&raw)?;
                Change::PushHome(link, name)
            }
            18 => {
                let raw = read_chunked(channel, 19, usize::from(slot)).await?;
                let (link, name) = decode_link_payload(&raw)?;
                Change::PushRoom(link, name)
            }
            20 => Change::SetHeight(read_float_tail(channel, slot).await?),
            22 => {
                let bytes = read_chunked(channel, 23, usize::from(slot)).await?;
                Change::SendChatbox(decode_chatbox_payload(&bytes)?)
            }
            24 => Change::SetChatboxTyping(slot != 0),
            25 => {
                let axis = InputAxis::from_code(slot).ok_or(INVALID)?;
                Change::SetInputAxis(axis, read_float_tail(channel, slot).await?)
            }
            26 => {
                let button = InputButton::from_code(slot >> 1).ok_or(INVALID)?;
                Change::SetInputButton(button, (slot & 1) != 0)
            }
            27 => {
                if slot > 6 {
                    return Err(INVALID.into());
                }
                Change::SetCameraMode(i32::from(slot))
            }
            28 => Change::TriggerCameraAction(CameraAction::from_code(slot).ok_or(INVALID)?),
            29 => {
                let toggle = CameraToggle::from_code(slot >> 1).ok_or(INVALID)?;
                Change::SetCameraToggle(toggle, (slot & 1) != 0)
            }
            30 => {
                let slider = CameraSlider::from_code(slot).ok_or(INVALID)?;
                Change::SetCameraSlider(slider, read_float_tail(channel, slot).await?)
            }
            31 => Change::SetDollyPlay(slot != 0),
            32 => Change::PlayDollyDelayed(read_float_tail(channel, slot).await?),
            _ => return Err(INVALID.into()),
        };
        Ok(Self {
            grant,
            slot,
            change,
        })
    }

    pub async fn send(&self, channel: &mut Channel) -> Result<()> {
        channel.send(&self.encode()).await?;
        match &self.change {
            Change::AddPublic(id) => {
                let uuid = Uuid::try_parse(id.as_str().strip_prefix("avtr_").ok_or(INVALID)?)
                    .map_err(|_| INVALID)?;
                let mut tail = [0; 19];
                tail[..16].copy_from_slice(uuid.as_bytes());
                tail[16] = 5;
                channel.send(&tail).await?;
            }
            Change::SetParam(ParamValue::Int(v)) => {
                let mut tail = [0; 19];
                tail[..4].copy_from_slice(&v.to_be_bytes());
                tail[16] = 11;
                tail[17..19].copy_from_slice(&self.slot.to_be_bytes());
                channel.send(&tail).await?;
            }
            Change::SetParam(ParamValue::Float(v)) => {
                let mut tail = [0; 19];
                tail[..4].copy_from_slice(&v.to_be_bytes());
                tail[16] = 11;
                tail[17..19].copy_from_slice(&self.slot.to_be_bytes());
                channel.send(&tail).await?;
            }
            Change::SaveLook(name) => {
                for frame in encode_chunked(15, name.as_bytes())? {
                    channel.send(&frame).await?;
                }
            }
            Change::PushHome(link, name) | Change::PushRoom(link, name) => {
                let bytes = encode_link_payload(link, name)?;
                for frame in encode_chunked(19, &bytes)? {
                    channel.send(&frame).await?;
                }
            }
            Change::SetHeight(meters) => send_float_tail(channel, self.slot, *meters).await?,
            Change::SendChatbox(msg) => {
                let bytes = encode_chatbox_payload(msg)?;
                for frame in encode_chunked(23, &bytes)? {
                    channel.send(&frame).await?;
                }
            }
            Change::SetInputAxis(_, value)
            | Change::SetCameraSlider(_, value)
            | Change::PlayDollyDelayed(value) => {
                send_float_tail(channel, self.slot, *value).await?;
            }
            _ => {}
        }
        Ok(())
    }
}

pub(super) fn command(
    action: Action,
    menu: &Menu,
    revision: u32,
    grant: Grant,
) -> Result<Option<Request>> {
    const CHANGED: &str = "The list changed. Choose again.";
    let stale = |rev: u32| rev != revision;
    let check_osc = |rev: u32, allowed: bool, what: &str| -> Result<()> {
        if stale(rev) {
            Err(CHANGED.into())
        } else if !allowed {
            Err(format!("Your friend turned off {what} controls."))
        } else {
            Ok(())
        }
    };
    let check_cam = |rev: u32| check_osc(rev, menu.osc.camera, "camera");
    let has_looks = !menu.toggles.is_empty()
        || menu
            .expression_menu
            .as_ref()
            .is_some_and(|m| !m.params.is_empty());
    let check_looks = |rev: u32| check_osc(rev, has_looks, "avatar toggle");
    let (slot, change) = match action {
        Action::AddPublic { value, revision } => {
            if stale(revision) {
                return Err(CHANGED.into());
            }
            if !menu.can_add {
                return Err("Your friend turned off adding avatars.".into());
            }
            let id = AvatarId::from_input(&value).ok_or("Paste a VRChat avatar link or ID.")?;
            (0, Change::AddPublic(id))
        }
        Action::Set {
            slot,
            enabled,
            revision,
        } => {
            if stale(revision) || usize::from(slot) >= menu.toggles.len() {
                return Err(CHANGED.into());
            }
            (slot, Change::Set(enabled))
        }
        Action::SetParam {
            slot,
            value,
            revision,
        } => {
            let valid = !stale(revision)
                && value.is_valid()
                && menu
                    .expression_menu
                    .as_ref()
                    .and_then(|m| m.params.get(usize::from(slot)))
                    .is_some_and(|p| p.value.matches_type(value));
            if !valid {
                return Err(CHANGED.into());
            }
            (slot, Change::SetParam(value))
        }
        Action::Wear { slot, revision } => {
            if stale(revision) || usize::from(slot) >= menu.avatars.len() {
                return Err(CHANGED.into());
            }
            if Some(slot) == menu.current {
                return Ok(None);
            }
            (slot, Change::Wear)
        }
        Action::Preview { slot, revision } => {
            if stale(revision)
                || !menu
                    .avatars
                    .get(usize::from(slot))
                    .is_some_and(|item| item.preview)
            {
                return Ok(None);
            }
            (slot, Change::Preview)
        }
        Action::MenuIcon { slot, revision } => {
            if stale(revision) || menu.expression_menu.is_none() {
                return Ok(None);
            }
            (slot, Change::MenuIcon)
        }
        Action::RestoreLook { revision } => {
            check_looks(revision)?;
            (0, Change::RestoreLook)
        }
        Action::ApplyLook { slot, revision } => {
            check_looks(revision)?;
            (slot, Change::ApplyLook)
        }
        Action::DeleteLook { slot, revision } => {
            check_looks(revision)?;
            (slot, Change::DeleteLook)
        }
        Action::SaveLook { name, revision } => {
            check_looks(revision)?;
            let clean = sanitize_text(&name, 40);
            if clean.is_empty() || clean.len() > 160 {
                return Err("Enter a look name.".into());
            }
            let len = u16::try_from(clean.len()).map_err(|_| INVALID)?;
            (len, Change::SaveLook(clean))
        }
        Action::PushHome { link, name } => {
            let len =
                u16::try_from(encode_link_payload(&link, &name)?.len()).map_err(|_| INVALID)?;
            (len, Change::PushHome(link, name))
        }
        Action::PushRoom { link, name } => {
            let len =
                u16::try_from(encode_link_payload(&link, &name)?.len()).map_err(|_| INVALID)?;
            (len, Change::PushRoom(link, name))
        }
        Action::SetHeight { meters, revision } => {
            check_osc(revision, menu.osc.height, "height")?;
            if !meters.is_finite() || !(MIN_EYE_HEIGHT..=MAX_EYE_HEIGHT).contains(&meters) {
                return Err("Enter a height between 0.1 and 100 meters.".into());
            }
            (0, Change::SetHeight(meters))
        }
        Action::SendChatbox {
            text,
            immediate,
            sound,
            revision,
        } => {
            check_osc(revision, menu.osc.chatbox, "chatbox")?;
            let msg = ChatboxMessage {
                text: sanitize_chatbox(&text),
                immediate,
                sound,
            };
            let slot = u16::try_from(encode_chatbox_payload(&msg)?.len()).map_err(|_| INVALID)?;
            (slot, Change::SendChatbox(msg))
        }
        Action::SetChatboxTyping { typing, revision } => {
            if stale(revision) {
                return Ok(None);
            }
            check_osc(revision, menu.osc.chatbox, "chatbox")?;
            (u16::from(typing), Change::SetChatboxTyping(typing))
        }
        Action::SetInputAxis {
            axis,
            value,
            revision,
        } => {
            if stale(revision) {
                return Ok(None);
            }
            check_osc(revision, menu.osc.movement, "movement")?;
            if !value.is_finite() {
                return Err(CHANGED.into());
            }
            let val = value.clamp(-1.0, 1.0);
            (axis.code(), Change::SetInputAxis(axis, val))
        }
        Action::SetInputButton {
            button,
            pressed,
            revision,
        } => {
            if stale(revision) {
                return Ok(None);
            }
            let (ok, what) = if button.is_voice() {
                (menu.osc.voice, "microphone")
            } else {
                (menu.osc.movement, "movement")
            };
            check_osc(revision, ok, what)?;
            let slot = (button.code() << 1) | u16::from(pressed);
            (slot, Change::SetInputButton(button, pressed))
        }
        Action::SetCameraMode { mode, revision } => {
            check_cam(revision)?;
            let slot = u16::try_from(mode)
                .ok()
                .filter(|&m| m <= 6)
                .ok_or(CHANGED)?;
            (slot, Change::SetCameraMode(mode))
        }
        Action::TriggerCamera { action, revision } => {
            check_cam(revision)?;
            (action.code(), Change::TriggerCameraAction(action))
        }
        Action::SetCameraToggle {
            toggle,
            enabled,
            revision,
        } => {
            check_cam(revision)?;
            let slot = (toggle.code() << 1) | u16::from(enabled);
            (slot, Change::SetCameraToggle(toggle, enabled))
        }
        Action::SetCameraSlider {
            slider,
            value,
            revision,
        } => {
            if stale(revision) {
                return Ok(None);
            }
            check_cam(revision)?;
            if !value.is_finite() {
                return Err(CHANGED.into());
            }
            let (min, max) = slider.bounds();
            let val = value.clamp(min, max);
            (slider.code(), Change::SetCameraSlider(slider, val))
        }
        Action::SetDollyPlay { play, revision } => {
            check_cam(revision)?;
            (u16::from(play), Change::SetDollyPlay(play))
        }
        Action::PlayDollyDelayed { seconds, revision } => {
            check_cam(revision)?;
            if !seconds.is_finite() {
                return Err(CHANGED.into());
            }
            (0, Change::PlayDollyDelayed(seconds.clamp(0.0, 60.0)))
        }
        _ => return Err(CHANGED.into()),
    };
    Ok(Some(Request {
        grant,
        slot,
        change,
    }))
}
