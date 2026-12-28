use super::{
    protocol::{Action, Grant, INVALID, Menu, Result},
    transport::Channel,
};
use std::time::Duration;
use uuid::Uuid;
use vrctogether::{
    config::sanitize_text,
    links::{AvatarId, Launch},
    osc::ParamValue,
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
}

const MAX_CHUNKED_BYTES: usize = 320;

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

async fn read_chunked(channel: &mut Channel, kind: u8, byte_len: usize) -> Result<Vec<u8>> {
    if byte_len == 0 || byte_len > MAX_CHUNKED_BYTES {
        return Err(INVALID.into());
    }
    let mut out = Vec::with_capacity(byte_len);
    for idx in 0..byte_len.div_ceil(16) {
        let mut tail = tokio::time::timeout(Duration::from_secs(4), channel.receive())
            .await
            .map_err(|_| INVALID)??;
        while tail == [0] {
            tail = tokio::time::timeout(Duration::from_secs(4), channel.receive())
                .await
                .map_err(|_| INVALID)??;
        }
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
                let tail = tokio::time::timeout(Duration::from_secs(2), channel.receive())
                    .await
                    .map_err(|_| INVALID)??;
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
                let tail = tokio::time::timeout(Duration::from_secs(2), channel.receive())
                    .await
                    .map_err(|_| INVALID)??;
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
            if stale(revision) {
                return Err(CHANGED.into());
            }
            (0, Change::RestoreLook)
        }
        Action::ApplyLook { slot, revision } => {
            if stale(revision) {
                return Err(CHANGED.into());
            }
            (slot, Change::ApplyLook)
        }
        Action::DeleteLook { slot, revision } => {
            if stale(revision) {
                return Err(CHANGED.into());
            }
            (slot, Change::DeleteLook)
        }
        Action::SaveLook { name, revision } => {
            if stale(revision) {
                return Err(CHANGED.into());
            }
            let clean = sanitize_text(&name, 40);
            if clean.is_empty() || clean.len() > 48 {
                return Err("Enter a look name.".into());
            }
            let len = u16::try_from(clean.len()).map_err(|_| INVALID)?;
            (len, Change::SaveLook(clean))
        }
        Action::PushHome { link, name } => {
            let payload = encode_link_payload(&link, &name)?;
            let len = u16::try_from(payload.len()).map_err(|_| INVALID)?;
            (len, Change::PushHome(link, name))
        }
        Action::PushRoom { link, name } => {
            let payload = encode_link_payload(&link, &name)?;
            let len = u16::try_from(payload.len()).map_err(|_| INVALID)?;
            (len, Change::PushRoom(link, name))
        }
        _ => return Err(CHANGED.into()),
    };
    Ok(Some(Request {
        grant,
        slot,
        change,
    }))
}
