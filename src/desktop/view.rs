use super::{
    Controller,
    pulse::{QueueNotice, RecentRoom},
    travel::InviteOutcome,
    update::UpdateView,
};
use serde::Serialize;
use vrctogether::{
    api::{Approval, Contact, InstanceInfo, Presence, TwoFactorMethod},
    config::Settings,
    links::{Launch, UserId},
};

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub error: bool,
}

#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MemberStatus {
    Idle,
    Here,
    InWorld,
    Online,
    Traveling,
    Queued,
    Sending,
    Invited,
    Offline,
    Failed,
    Yourself,
}

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemberView {
    pub id: UserId,
    pub name: String,
    pub active: bool,
    pub status: MemberStatus,
    pub can_invite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join_link: Option<Launch>,
    pub can_ask: bool,
    pub asked: bool,
}

#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub current: usize,
    pub total: usize,
}

#[derive(Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub settings: Settings,
    pub party: Vec<MemberView>,
    pub present_names: Vec<String>,
    pub active_count: usize,
    pub running: bool,
    pub controls_active: bool,
    pub world: Option<String>,
    pub world_link: Option<Launch>,
    pub room_info: Option<InstanceInfo>,
    pub recent_rooms: Vec<RecentRoom>,
    pub queue_ready: Option<QueueNotice>,
    pub pulse_connected: bool,
    pub at_home: bool,
    pub auto_invite: bool,
    pub can_auto: bool,
    pub can_invite: bool,
    pub sending: bool,
    pub invite_progress: Option<Progress>,
    pub opening: bool,
    pub startup: bool,
    pub launch_with_game: bool,
    pub steam_home: bool,
    pub pending_steam_home: bool,
    pub pending_steam_clear_home: bool,
    pub pending_steam_launch: Option<bool>,
    pub feedback: Option<Notice>,
    pub account: Option<String>,
    pub account_error: Option<String>,
    pub auth_busy: bool,
    pub signing_out: bool,
    pub approval: Option<Approval>,
    pub two_factor: Option<Vec<TwoFactorMethod>>,
    pub directory: Vec<Contact>,
    pub directory_busy: bool,
    pub directory_loaded: bool,
    pub directory_error: Option<String>,
    pub update: UpdateView,
    pub steam_busy: bool,
    pub steam_message: Option<Notice>,
    pub config_error: Option<String>,
    pub can_repair: bool,
}

impl Controller {
    pub fn local_account_id(&self) -> Option<&UserId> {
        self.auth.account.as_ref().map(|(_, user)| &user.id)
    }

    pub fn has_eligible_active(&self, cfg: &Settings) -> bool {
        let local = self.local_account_id();
        cfg.active_friends()
            .any(|f| local.is_none_or(|me| f.id != *me))
    }

    pub fn friend_label(&self, id: &UserId) -> String {
        self.cfg
            .friends
            .iter()
            .find(|f| f.id == *id)
            .map(|f| f.name.trim())
            .filter(|name| !name.is_empty())
            .map_or_else(|| "Your friend".into(), str::to_owned)
    }

    pub fn can_auto(&self) -> bool {
        self.process_error.is_none()
            && self.game.is_some()
            && self.auth.account.is_some()
            && self.has_eligible_active(&self.cfg)
    }

    fn member_status(&self, id: &UserId) -> MemberStatus {
        if self.local_account_id() == Some(id) {
            return MemberStatus::Yourself;
        }
        if self.session.is_present(id) {
            return MemberStatus::Here;
        }
        if let Some(wave) = &self.wave {
            if wave.current.as_ref() == Some(id) {
                return MemberStatus::Sending;
            }
            if wave.queue.iter().any(|queued| queued == id) {
                return MemberStatus::Queued;
            }
        }
        if let Some(outcome) = self.invite_states.get(id) {
            return match outcome {
                InviteOutcome::Invited => MemberStatus::Invited,
                InviteOutcome::Here => MemberStatus::Here,
                InviteOutcome::Offline => MemberStatus::Offline,
                InviteOutcome::Failed => MemberStatus::Failed,
            };
        }
        if let Some(live) = self.pulse.live(id) {
            if self
                .session
                .room
                .as_ref()
                .zip(live.location.as_ref())
                .is_some_and(|(room, loc)| room.link.same_room(loc.location()))
            {
                return MemberStatus::Here;
            }
            if live.traveling {
                return MemberStatus::Traveling;
            }
            return match live.presence {
                Presence::InWorld => MemberStatus::InWorld,
                Presence::Web => MemberStatus::Online,
                Presence::Offline => MemberStatus::Offline,
            };
        }
        MemberStatus::Idle
    }

    pub fn view(&self) -> View {
        let s = &self.session;
        let local = self.local_account_id();
        let can_single_base = self.can_invite_single_base();
        let signed_in = self.auth.account.is_some() && self.auth.ready().is_ok();
        let party: Vec<MemberView> = self
            .cfg
            .friends
            .iter()
            .filter(|_| self.cfg.party_enabled)
            .map(|f| {
                let status = self.member_status(&f.id);
                let is_self = local == Some(&f.id);
                let can_invite = can_single_base && f.active && !is_self && !s.is_present(&f.id);
                let live = (!is_self && !s.is_present(&f.id))
                    .then(|| self.pulse.live(&f.id))
                    .flatten();
                let join_link = live
                    .and_then(|l| l.location.as_ref())
                    .filter(|loc| !s.in_room(loc))
                    .cloned();
                let asked = self.pulse.recently_asked(&f.id);
                let can_ask = signed_in
                    && !is_self
                    && !s.is_present(&f.id)
                    && join_link.is_none()
                    && live.is_some_and(|l| l.presence == Presence::InWorld)
                    && self.pulse.can_ask(&f.id);
                MemberView {
                    id: f.id.clone(),
                    name: if f.name.trim().is_empty() {
                        "VRChat friend".into()
                    } else {
                        f.name.clone()
                    },
                    active: f.active,
                    status,
                    can_invite,
                    join_link,
                    can_ask,
                    asked,
                }
            })
            .collect();
        let present_names: Vec<String> = s
            .present_friends(&self.cfg)
            .filter(|f| local != Some(&f.id))
            .map(|f| {
                if f.name.trim().is_empty() {
                    "Your friend".into()
                } else {
                    f.name.clone()
                }
            })
            .collect();
        let active_count = self
            .cfg
            .active_friends()
            .filter(|f| local != Some(&f.id))
            .count();
        let has_only_self =
            self.auth.account.is_some() && self.cfg.has_active_friends() && active_count == 0;
        let invite_progress = self.wave.as_ref().filter(|w| w.total > 1).map(|w| {
            let current = (w.completed + usize::from(w.current.is_some())).min(w.total);
            Progress {
                current,
                total: w.total,
            }
        });
        View {
            settings: self.cfg.clone(),
            party,
            present_names,
            active_count,
            running: self.game.is_some(),
            controls_active: self.controls.active(),
            world: s.room.as_ref().map(|r| r.name.clone()),
            world_link: s.room.as_ref().map(|r| r.link.clone()),
            room_info: self.pulse.room_info(s.room.as_ref()),
            recent_rooms: self.pulse.recent_for_rejoin(s.room.as_ref()),
            queue_ready: self.pulse.queue_ready.clone(),
            pulse_connected: self.pulse.connected,
            at_home: self.cfg.home_enabled
                && self
                    .cfg
                    .home
                    .as_ref()
                    .is_some_and(|home| s.in_room(&home.link)),
            auto_invite: s.auto_invite,
            can_auto: self.can_auto(),
            can_invite: self.can_invite(),
            sending: self.inviting.busy(),
            invite_progress,
            opening: self.opening.busy(),
            startup: self.startup,
            launch_with_game: self.steam_state.launch_with_game,
            steam_home: self.steam_state.home_link,
            pending_steam_home: self.cfg.pending_steam_home,
            pending_steam_clear_home: self.cfg.pending_steam_clear_home,
            pending_steam_launch: self.cfg.pending_steam_launch,
            feedback: if let Some(message) = self.process_error {
                Some(Notice {
                    text: message.into(),
                    error: true,
                })
            } else if self.log_error {
                Some(Notice {
                    text: "Can’t read the VRChat log. Retrying…".into(),
                    error: true,
                })
            } else if has_only_self {
                Some(Notice {
                    text: "That’s your profile. Choose a friend to send invites.".into(),
                    error: true,
                })
            } else {
                self.feedback.clone()
            },
            account: self
                .auth
                .account
                .as_ref()
                .map(|(_, a)| a.display_name.clone()),
            account_error: self.auth.error.clone(),
            auth_busy: self.auth.job.busy(),
            signing_out: self.auth.signing_out,
            approval: self.auth.approval.clone(),
            two_factor: self.auth.two_factor(),
            directory: self.directory.clone(),
            directory_busy: self.directory_job.busy(),
            directory_loaded: self.directory_loaded,
            directory_error: self.directory_error.clone(),
            update: self.updates.view(),
            steam_busy: self.steam.busy(),
            steam_message: self.steam_message.clone(),
            config_error: self.config_error.map(String::from),
            can_repair: self.config_error == Some(super::storage::DAMAGED) && !self.steam.busy(),
        }
    }
}
