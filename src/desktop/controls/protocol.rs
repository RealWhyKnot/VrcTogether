use super::{
    menu::{self, ExpressionMenu},
    remember::Store,
    transport::Channel,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::Cursor,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::mpsc,
    time::{Instant, MissedTickBehavior, interval_at},
};
use uuid::Uuid;
use vrctogether::{
    api::MAX_AVATARS,
    config::is_unsafe_text_char,
    links::{AvatarId, UserId},
    osc::{ParamValue, valid_toggle},
};

pub(super) type Result<Value> = std::result::Result<Value, String>;
pub(super) const INVALID: &str = "The controls changed. Connect again.";
pub(super) const CONFIRM_LIMIT: Duration = Duration::from_secs(120);
pub(super) const DURATION: Duration = Duration::from_secs(3600);
pub(super) type Grant = [u8; 16];

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct PublicAccess {
    pub share: bool,
    pub add: bool,
}

#[derive(Serialize)]
pub(super) struct PublicItem {
    pub id: AvatarId,
    pub name: String,
}

#[derive(Clone, Default)]
pub(super) struct Revocation(Arc<Mutex<bool>>);

impl Revocation {
    pub fn stop(&self) {
        if let Ok(mut revoked) = self.0.lock() {
            *revoked = true;
        }
    }

    pub fn apply(
        &self,
        write: impl FnOnce() -> std::result::Result<(), &'static str>,
    ) -> Result<()> {
        let revoked = self.0.lock().map_err(|_| INVALID)?;
        if *revoked {
            return Err(INVALID.into());
        }
        write()?;
        drop(revoked);
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Action {
    Scan {
        selection: Vec<String>,
        #[serde(default, rename = "allToggles")]
        all_toggles: bool,
        avatars: bool,
        #[serde(default)]
        public: PublicAccess,
        revision: u32,
    },
    Share {
        selection: Vec<String>,
        #[serde(default, rename = "allToggles")]
        all_toggles: bool,
        avatars: bool,
        #[serde(default)]
        public: PublicAccess,
        revision: u32,
    },
    AddPublic {
        value: String,
        revision: u32,
    },
    RemovePublic {
        id: AvatarId,
        revision: u32,
    },
    Approve {
        number: String,
        remember: bool,
    },
    Set {
        slot: u16,
        enabled: bool,
        revision: u32,
    },
    SetParam {
        slot: u16,
        value: ParamValue,
        revision: u32,
    },
    Wear {
        slot: u16,
        revision: u32,
    },
    Preview {
        slot: u16,
        revision: u32,
    },
    MenuIcon {
        slot: u16,
        revision: u32,
    },
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Choice {
    pub name: String,
    pub purchased: bool,
    pub preview: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub public: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Menu {
    pub toggles: Vec<(String, bool)>,
    pub avatars: Vec<Choice>,
    pub current: Option<u16>,
    #[serde(default, rename = "canAdd", skip_serializing_if = "std::ops::Not::not")]
    pub can_add: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub added: bool,
    #[serde(
        default,
        rename = "avatarsPending",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub avatars_pending: bool,
    #[serde(
        default,
        rename = "expressionMenu",
        skip_serializing_if = "Option::is_none"
    )]
    pub expression_menu: Option<ExpressionMenu>,
}

impl Menu {
    pub fn valid_selection(&self) -> bool {
        let mut seen = HashSet::new();
        self.toggles.len() <= 8192
            && self
                .current
                .is_none_or(|i| usize::from(i) < self.avatars.len())
            && self
                .toggles
                .iter()
                .all(|(name, _)| valid_toggle(name) && seen.insert(name))
            && self
                .expression_menu
                .as_ref()
                .is_none_or(ExpressionMenu::valid)
    }

    pub fn has_controls(&self) -> bool {
        self.can_add
            || !self.toggles.is_empty()
            || !self.avatars.is_empty()
            || self
                .expression_menu
                .as_ref()
                .is_some_and(|m| !m.items.is_empty())
    }

    pub fn valid(&self) -> bool {
        self.valid_selection()
            && (!self.added || (self.can_add && self.avatars.last().is_some_and(|a| a.public)))
            && self.avatars.len() <= MAX_AVATARS
            && self.avatars.iter().all(|item| {
                !(item.public && item.purchased)
                    && !item.name.trim().is_empty()
                    && item.name.len() <= 400
                    && !item.name.chars().any(is_unsafe_text_char)
            })
    }
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub(super) enum Feedback {
    Updated,
    Changing,
    Unchanged,
    Wait,
    Switched,
    NotPublic,
    AlreadyListed,
    ListFull,
    Unavailable,
    Denied,
    Limited,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Packet {
    Remember {
        secret: [u8; 32],
    },
    Access {
        grant: Grant,
        menu: Menu,
    },
    Selection {
        grant: Grant,
        toggles: Vec<(String, bool)>,
        current: Option<u16>,
        #[serde(
            default,
            rename = "expressionMenu",
            skip_serializing_if = "Option::is_none"
        )]
        expression_menu: Option<ExpressionMenu>,
    },
    Values {
        values: Vec<bool>,
    },
    ParamValues {
        values: Vec<ParamValue>,
    },
    Feedback {
        result: Feedback,
    },
    Image {
        slot: u16,
        jpeg: String,
    },
    MenuIcon {
        slot: u16,
        data: String,
    },
}

impl Packet {
    pub async fn send(self, channel: &mut Channel) -> Result<()> {
        let data = serde_json::to_vec(&self).map_err(|_| INVALID)?;
        channel.publish(&data).await?;
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum Event {
    Choose {
        avatar: AvatarId,
        toggles: Vec<(String, bool)>,
        selected: Vec<String>,
        #[serde(rename = "allToggles")]
        all_toggles: bool,
        avatars: bool,
        public: PublicAccess,
        items: Vec<PublicItem>,
        live: bool,
        revision: u32,
    },
    PublicList {
        items: Vec<PublicItem>,
        revision: u32,
    },
    Loading {
        library: bool,
    },
    Invite {
        code: String,
    },
    Confirm {
        number: String,
        owner: bool,
        remember: bool,
    },
    Remembered,
    Control {
        menu: Menu,
        revision: u32,
    },
    Selection {
        toggles: Vec<(String, bool)>,
        current: Option<u16>,
        #[serde(
            default,
            rename = "expressionMenu",
            skip_serializing_if = "Option::is_none"
        )]
        expression_menu: Option<ExpressionMenu>,
        revision: u32,
    },
    Values {
        values: Vec<bool>,
    },
    ParamValues {
        values: Vec<ParamValue>,
    },
    Feedback {
        result: Feedback,
    },
    Image {
        slot: u16,
        jpeg: String,
        revision: u32,
    },
    MenuIcon {
        slot: u16,
        data: String,
        revision: u32,
    },
    Error {
        message: String,
    },
    End {
        message: String,
    },
}

pub(super) struct Interface {
    pub actions: mpsc::Receiver<Action>,
    pub events: mpsc::Sender<Event>,
    pub permission: Revocation,
    pub store: Store,
    pub log_dir: PathBuf,
    pub user: Option<UserId>,
}

impl Interface {
    pub fn emit(&self, event: Event) -> Result<()> {
        self.events
            .try_send(event)
            .map_err(|_| "Reopen Avatar controls.".into())
    }

    pub fn error(&self, message: impl Into<String>) -> Result<()> {
        self.emit(Event::Error {
            message: message.into(),
        })
    }
}

pub(super) enum Change {
    Set(bool),
    SetParam(ParamValue),
    Wear,
    Preview,
    MenuIcon,
    AddPublic(AvatarId),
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
            _ => return Err(INVALID.into()),
        };
        Ok(Self {
            grant,
            slot,
            change,
        })
    }
}

pub(super) fn heartbeat() -> tokio::time::Interval {
    let period = Duration::from_secs(8);
    let mut timer = interval_at(Instant::now() + period, period);
    timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    timer
}

pub(super) fn jpeg(data: &[u8]) -> String {
    STANDARD.encode(data)
}

pub(super) fn valid_preview(data: &str) -> bool {
    data.is_empty()
        || (data.len() <= 175_000
            && STANDARD.decode(data).is_ok_and(|bytes| {
                bytes.len() <= 128 * 1024
                    && bytes.ends_with(&[0xff, 0xd9])
                    && matches!(
                        ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg)
                            .into_dimensions(),
                        Ok((1..=384, 1..=288))
                    )
            }))
}

pub(super) fn valid_icon(data: &str) -> bool {
    menu::valid_icon(data)
}

pub(super) fn command(action: Action, menu: &Menu, revision: u32, grant: Grant) -> Option<Request> {
    let (slot, change) = match action {
        Action::AddPublic {
            value,
            revision: rev,
        } if menu.can_add && rev == revision => {
            (0, Change::AddPublic(AvatarId::from_input(&value)?))
        }
        Action::Set {
            slot,
            enabled,
            revision: rev,
        } if rev == revision && usize::from(slot) < menu.toggles.len() => {
            (slot, Change::Set(enabled))
        }
        Action::SetParam {
            slot,
            value,
            revision: rev,
        } if rev == revision
            && value.is_valid()
            && menu
                .expression_menu
                .as_ref()
                .and_then(|m| m.params.get(usize::from(slot)))
                .is_some_and(|p| p.value.matches_type(value)) =>
        {
            (slot, Change::SetParam(value))
        }
        Action::Wear {
            slot,
            revision: rev,
        } if rev == revision
            && usize::from(slot) < menu.avatars.len()
            && Some(slot) != menu.current =>
        {
            (slot, Change::Wear)
        }
        Action::Preview {
            slot,
            revision: rev,
        } if rev == revision
            && menu
                .avatars
                .get(usize::from(slot))
                .is_some_and(|item| item.preview) =>
        {
            (slot, Change::Preview)
        }
        Action::MenuIcon {
            slot,
            revision: rev,
        } if rev == revision && menu.expression_menu.is_some() => (slot, Change::MenuIcon),
        _ => return None,
    };
    Some(Request {
        grant,
        slot,
        change,
    })
}

impl Request {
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
            _ => {}
        }
        Ok(())
    }
}
