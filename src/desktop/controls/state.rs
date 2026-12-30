use super::menu::ExpressionMenu;
use super::protocol::{Event, Feedback, Menu, OscAccess, PublicAccess, PublicItem};
use serde::Serialize;
use std::collections::BTreeMap;
use vrctogether::{links::AvatarId, osc::ParamValue};

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CachedState {
    pub phase: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invite_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirm_number: Option<String>,
    pub confirm_owner: bool,
    pub confirm_remember: bool,
    pub loading_library: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choose: Option<CachedChoose>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) menu: Option<Menu>,
    pub revision: u32,
    pub looks: Vec<String>,
    pub can_restore: bool,
    pub previews: BTreeMap<u16, String>,
    pub icons: BTreeMap<u16, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) last_feedback: Option<Feedback>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CachedChoose {
    pub avatar: AvatarId,
    pub toggles: Vec<(String, bool)>,
    pub selected: Vec<String>,
    pub all_toggles: bool,
    pub avatars: bool,
    pub public: PublicAccess,
    pub osc: OscAccess,
    pub(super) items: Vec<PublicItem>,
    pub live: bool,
    pub revision: u32,
}

impl CachedState {
    pub(super) fn apply(&mut self, event: &Event) {
        match event {
            Event::Loading { library } => {
                self.phase = "loading";
                self.loading_library = *library;
                self.error = None;
            }
            Event::Invite { code } => {
                self.phase = "invite";
                self.invite_code = Some(code.clone());
                self.confirm_number = None;
                self.error = None;
            }
            Event::Confirm {
                number,
                owner,
                remember,
            } => {
                self.phase = "confirm";
                self.confirm_number = Some(number.clone());
                self.confirm_owner = *owner;
                self.confirm_remember = *remember;
                self.error = None;
            }
            Event::Remembered { .. } => {}
            Event::Choose {
                avatar,
                toggles,
                selected,
                all_toggles,
                avatars,
                public,
                osc,
                items,
                live,
                revision,
            } => {
                if !matches!(self.phase, "invite" | "confirm") || *live {
                    self.phase = if *live { "owner-live" } else { "owner-setup" };
                }
                self.revision = *revision;
                self.choose = Some(CachedChoose {
                    avatar: avatar.clone(),
                    toggles: toggles.clone(),
                    selected: selected.clone(),
                    all_toggles: *all_toggles,
                    avatars: *avatars,
                    public: *public,
                    osc: *osc,
                    items: items.clone(),
                    live: *live,
                    revision: *revision,
                });
                self.error = None;
            }
            Event::PublicList { items, revision } => {
                self.revision = *revision;
                if let Some(choose) = &mut self.choose {
                    choose.items = items.clone();
                    choose.revision = *revision;
                }
            }
            Event::Control { menu, revision } => {
                self.phase = "guest-live";
                self.revision = *revision;
                self.menu = Some(menu.clone());
                self.previews.clear();
                self.icons.clear();
                self.error = None;
            }
            Event::Selection {
                toggles,
                current,
                expression_menu,
                revision,
            } => {
                self.revision = *revision;
                if let Some(menu) = &mut self.menu {
                    menu.toggles = toggles.clone();
                    menu.current = *current;
                    menu.expression_menu = expression_menu.clone();
                }
                self.icons.clear();
            }
            Event::Values { values } => {
                if let Some(menu) = &mut self.menu {
                    for ((_, slot), value) in menu.toggles.iter_mut().zip(values) {
                        *slot = *value;
                    }
                }
                if let Some(choose) = &mut self.choose {
                    for ((_, slot), value) in choose.toggles.iter_mut().zip(values) {
                        *slot = *value;
                    }
                }
            }
            Event::ParamValues { values } => {
                if let Some(menu) = &mut self.menu
                    && let Some(expr) = &mut menu.expression_menu
                {
                    apply_param_values(expr, values);
                }
            }
            Event::Height { height } => {
                if let Some(menu) = &mut self.menu {
                    menu.height = Some(*height);
                }
            }
            Event::Camera { camera } => {
                if let Some(menu) = &mut self.menu {
                    menu.camera = Some(camera.clone());
                }
            }
            Event::Looks {
                looks, can_restore, ..
            } => {
                self.looks = looks.clone();
                self.can_restore = *can_restore;
            }
            Event::Feedback { result } => {
                self.last_feedback = Some(*result);
            }
            Event::Image {
                slot,
                jpeg,
                revision,
            } if *revision == self.revision => {
                self.previews.insert(*slot, jpeg.clone());
            }
            Event::MenuIcon {
                slot,
                data,
                revision,
            } if *revision == self.revision => {
                self.icons.insert(*slot, data.clone());
            }
            Event::Image { .. } | Event::MenuIcon { .. } => {}
            Event::Error { message } => {
                self.error = Some(message.clone());
            }
            Event::End { message } => {
                self.phase = "idle";
                self.invite_code = None;
                self.confirm_number = None;
                if !message.is_empty() {
                    self.error = Some(message.clone());
                }
            }
        }
    }
}

fn apply_param_values(expr: &mut ExpressionMenu, values: &[ParamValue]) {
    for (slot, value) in expr.params.iter_mut().zip(values) {
        slot.value = *value;
    }
}
