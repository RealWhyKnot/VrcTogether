pub(super) use super::wire::{Change, Request, command};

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
use vrctogether::{
    api::MAX_AVATARS,
    config::is_unsafe_text_char,
    links::{AvatarId, Launch, UserId},
    osc::{
        CameraAction, CameraSlider, CameraState, CameraToggle, HeightState, InputAxis, InputButton,
        ParamValue, valid_toggle,
    },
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

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OscAccess {
    #[serde(default)]
    pub height: bool,
    #[serde(default)]
    pub chatbox: bool,
    #[serde(default)]
    pub movement: bool,
    #[serde(default)]
    pub voice: bool,
    #[serde(default)]
    pub camera: bool,
}

impl OscAccess {
    pub const fn any(self) -> bool {
        self.height || self.chatbox || self.movement || self.voice || self.camera
    }

    pub const fn is_empty(&self) -> bool {
        !self.any()
    }
}

const fn yes() -> bool {
    true
}

#[derive(Clone, Serialize)]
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
        #[serde(default)]
        osc: OscAccess,
        revision: u32,
    },
    Share {
        selection: Vec<String>,
        #[serde(default, rename = "allToggles")]
        all_toggles: bool,
        avatars: bool,
        #[serde(default)]
        public: PublicAccess,
        #[serde(default)]
        osc: OscAccess,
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
    SaveLook {
        name: String,
        revision: u32,
    },
    ApplyLook {
        slot: u16,
        revision: u32,
    },
    DeleteLook {
        slot: u16,
        revision: u32,
    },
    RestoreLook {
        revision: u32,
    },
    PushHome {
        link: Launch,
        name: String,
    },
    PushRoom {
        link: Launch,
        name: String,
    },
    SetHeight {
        meters: f32,
        revision: u32,
    },
    SendChatbox {
        text: String,
        #[serde(default = "yes")]
        immediate: bool,
        #[serde(default = "yes")]
        sound: bool,
        revision: u32,
    },
    SetChatboxTyping {
        typing: bool,
        revision: u32,
    },
    SetInputAxis {
        axis: InputAxis,
        value: f32,
        revision: u32,
    },
    SetInputButton {
        button: InputButton,
        pressed: bool,
        revision: u32,
    },
    SetCameraMode {
        mode: i32,
        revision: u32,
    },
    TriggerCamera {
        action: CameraAction,
        revision: u32,
    },
    SetCameraToggle {
        toggle: CameraToggle,
        enabled: bool,
        revision: u32,
    },
    SetCameraSlider {
        slider: CameraSlider,
        value: f32,
        revision: u32,
    },
    SetDollyPlay {
        play: bool,
        revision: u32,
    },
    PlayDollyDelayed {
        seconds: f32,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favorite: bool,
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
    #[serde(default, skip_serializing_if = "OscAccess::is_empty")]
    pub osc: OscAccess,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<HeightState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraState>,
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
            && self.height.as_ref().is_none_or(HeightState::valid)
            && self.camera.as_ref().is_none_or(CameraState::valid)
    }

    pub fn has_controls(&self) -> bool {
        self.can_add
            || self.osc.any()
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
                    && !(item.favorite && (item.public || item.purchased))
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
    Height {
        height: HeightState,
    },
    Camera {
        camera: CameraState,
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
    Looks {
        looks: Vec<String>,
        #[serde(rename = "canRestore")]
        can_restore: bool,
    },
    HomeShare {
        link: Launch,
        name: String,
    },
    RoomShare {
        link: Launch,
        name: String,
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
        osc: OscAccess,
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
    Remembered {
        id: String,
    },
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
    Height {
        height: HeightState,
    },
    Camera {
        camera: CameraState,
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
    Looks {
        looks: Vec<String>,
        #[serde(rename = "canRestore")]
        can_restore: bool,
        revision: u32,
    },
    Error {
        message: String,
    },
    End {
        message: String,
    },
}

#[derive(Clone, Debug)]
pub(crate) enum CompanionSignal {
    HomeSync {
        from_label: String,
        link: Launch,
        name: String,
    },
    RoomFollow {
        from_label: String,
        link: Launch,
    },
}

pub(super) struct Interface {
    pub link_id: Option<String>,
    pub label: String,
    pub actions: mpsc::Receiver<Action>,
    pub events: mpsc::Sender<Event>,
    pub companion: mpsc::Sender<CompanionSignal>,
    pub permission: Revocation,
    pub store: Store,
    pub log_dir: PathBuf,
    pub user: Option<UserId>,
}

impl Interface {
    pub fn emit(&self, event: Event) -> Result<()> {
        let _ = self.events.try_send(event);
        Ok(())
    }

    pub fn error(&self, message: impl Into<String>) -> Result<()> {
        self.emit(Event::Error {
            message: message.into(),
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
