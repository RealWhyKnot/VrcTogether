use super::{Controller, platform};
use std::{collections::VecDeque, time::Duration};
use tokio::time::{Instant, sleep};
use vrctogether::{
    api::{Failure, Invite},
    links::{Launch, UserId},
    pipe,
    session::{Action, Room},
};

const INVITE_PACE: Duration = Duration::from_millis(850);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Home,
    Incoming,
    Manual,
    Join,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InviteOutcome {
    Invited,
    Here,
    Offline,
    Failed,
}

pub struct InviteWave {
    pub room: Room,
    pub automatic: bool,
    pub queue: VecDeque<UserId>,
    pub current: Option<UserId>,
    pub total: usize,
    pub completed: usize,
    pub sent: usize,
    pub here: usize,
    pub offline: usize,
    pub failed: usize,
    pub single_name: Option<String>,
}

impl Controller {
    fn invite_ready_common(&self) -> bool {
        self.can_auto()
            && self.session.room.is_some()
            && !self.inviting.busy()
            && !self.log_error
            && self.pending_action.is_none()
            && !self.opening.busy()
            && self.auth.ready().is_ok()
    }

    pub fn can_invite_single_base(&self) -> bool {
        self.invite_ready_common()
            && self
                .last_send
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
    }

    pub fn can_invite(&self) -> bool {
        let cooldown = if self.last_wave_multi {
            Duration::from_secs(4)
        } else {
            Duration::from_secs(2)
        };
        self.invite_ready_common()
            && self
                .session
                .has_uninvited_party(&self.cfg, self.local_account_id())
            && self.last_send.is_none_or(|t| t.elapsed() >= cooldown)
    }

    pub fn invite(&mut self, automatic: bool, target: Option<UserId>) -> Result<(), &'static str> {
        self.auth.ready()?;
        let room = self.session.room.clone().ok_or("Join a world first.")?;
        if automatic && (!self.session.auto_invite || room.solo_home) {
            return Ok(());
        }
        let local = self
            .auth
            .account
            .as_ref()
            .ok_or("Sign in to VRChat first.")?
            .1
            .id
            .clone();
        let targets: Vec<UserId> = if let Some(id) = target {
            if !self.can_invite_single_base() {
                return Err("Wait for a room and try again.");
            }
            if id == local {
                return Err("Choose a friend’s profile instead of your own.");
            }
            if !self.cfg.is_active_friend(&id) {
                return Err("Enable this friend in your party first.");
            }
            if self.session.is_present(&id) {
                return Err("This friend is already in your room.");
            }
            vec![id]
        } else {
            if !self.can_invite() {
                if automatic {
                    return Ok(());
                }
                return Err("Wait for a room and try again.");
            }
            self.cfg
                .active_friends()
                .filter(|f| f.id != local && !self.session.is_present(&f.id))
                .map(|f| f.id.clone())
                .collect()
        };
        if targets.is_empty() {
            if automatic {
                return Ok(());
            }
            return Err("Everyone in your party is already here.");
        }
        for id in &targets {
            self.invite_states.remove(id);
        }
        let single_name = (targets.len() == 1).then(|| self.friend_label(&targets[0]));
        self.last_send = Some(Instant::now());
        self.last_wave_multi = targets.len() > 1;
        self.feedback = None;
        self.wave = Some(InviteWave {
            room,
            automatic,
            total: targets.len(),
            queue: targets.into_iter().collect(),
            current: None,
            completed: 0,
            sent: 0,
            here: 0,
            offline: 0,
            failed: 0,
            single_name,
        });
        self.advance_wave(false);
        Ok(())
    }

    pub fn cancel_invite(&mut self) {
        self.inviting.cancel();
        if let Some(wave) = self.wave.take() {
            if wave.sent > 0 {
                let text = if wave.sent == 1 {
                    "Stopped invites after inviting 1 friend.".to_owned()
                } else {
                    format!("Stopped invites after inviting {} friends.", wave.sent)
                };
                self.note(&text, false);
            } else {
                self.note("Invites canceled.", false);
            }
        }
    }

    pub(super) fn advance_wave(&mut self, pace: bool) {
        let local = self.local_account_id().cloned();
        let api = self.auth.account.as_ref().map(|(api, _)| api.clone());
        let Some(api) = api else {
            self.wave = None;
            return;
        };
        let next = {
            let Some(wave) = self.wave.as_mut() else {
                return;
            };
            let mut chosen = None;
            while let Some(id) = wave.queue.pop_front() {
                if self.session.is_present(&id) {
                    self.invite_states.insert(id, InviteOutcome::Here);
                    wave.here += 1;
                    wave.completed += 1;
                    continue;
                }
                if local.as_ref() == Some(&id) || !self.cfg.is_active_friend(&id) {
                    wave.total = wave.total.saturating_sub(1);
                    continue;
                }
                if wave.automatic
                    && self.pulse.connected
                    && let Some(live) = self.pulse.live(&id)
                {
                    if live
                        .location
                        .as_ref()
                        .is_some_and(|loc| wave.room.link.same_room(loc.location()))
                    {
                        self.invite_states.insert(id, InviteOutcome::Here);
                        wave.here += 1;
                        wave.completed += 1;
                        continue;
                    }
                    if live.presence == vrctogether::api::Presence::Offline {
                        self.invite_states.insert(id, InviteOutcome::Offline);
                        wave.offline += 1;
                        wave.completed += 1;
                        continue;
                    }
                }
                let skip_presence =
                    wave.automatic && self.pulse.connected && self.pulse.live(&id).is_some();
                wave.current = Some(id.clone());
                chosen = Some((id, wave.room.clone(), wave.automatic, skip_presence));
                break;
            }
            chosen
        };
        if let Some((id, room, automatic, skip_presence)) = next {
            let delay = if pace { INVITE_PACE } else { Duration::ZERO };
            self.inviting.start(async move {
                if !delay.is_zero() {
                    sleep(delay).await;
                }
                if skip_presence {
                    api.send_invite(&id, &room).await
                } else {
                    api.invite(&id, &room, automatic).await
                }
            });
        } else if let Some(wave) = self.wave.take() {
            self.last_send = Some(Instant::now());
            self.finish_wave(&wave, None);
        }
    }

    pub fn sent(&mut self, result: Result<Result<Invite, Failure>, &'static str>) {
        let Some(id) = self.wave.as_mut().and_then(|w| w.current.take()) else {
            return;
        };
        let mut fatal: Option<String> = None;
        let mut expired_session = false;
        let mut warn_member = false;
        if let Some(wave) = self.wave.as_mut() {
            match result {
                Ok(Ok(Invite::Sent)) => {
                    self.invite_states.insert(id, InviteOutcome::Invited);
                    wave.sent += 1;
                    wave.completed += 1;
                }
                Ok(Ok(Invite::Here)) => {
                    self.invite_states.insert(id, InviteOutcome::Here);
                    wave.here += 1;
                    wave.completed += 1;
                }
                Ok(Ok(Invite::Offline)) => {
                    self.invite_states.insert(id, InviteOutcome::Offline);
                    wave.offline += 1;
                    wave.completed += 1;
                }
                Ok(Err(err)) => {
                    self.invite_states.insert(id, InviteOutcome::Failed);
                    wave.failed += 1;
                    wave.completed += 1;
                    self.auth.failure(err);
                    if self.auth.account.is_none() {
                        expired_session = true;
                    }
                    let stop_wave = matches!(
                        err,
                        Failure::Expired
                            | Failure::RateLimited(_)
                            | Failure::Network
                            | Failure::Timeout
                    );
                    if stop_wave || wave.total <= 1 {
                        fatal = Some(err.message());
                    } else {
                        warn_member = true;
                    }
                }
                Err(msg) => {
                    self.invite_states.insert(id, InviteOutcome::Failed);
                    wave.failed += 1;
                    wave.completed += 1;
                    fatal = Some(msg.into());
                }
            }
        }
        if expired_session {
            self.clear_directory();
            self.session.auto_invite = false;
        }
        if warn_member {
            self.log("WARN", "Couldn’t invite one party member.");
        }
        if let Some(err) = fatal {
            if let Some(wave) = self.wave.take() {
                self.last_send = Some(Instant::now());
                self.finish_wave(&wave, Some(&err));
            }
            return;
        }
        self.advance_wave(true);
    }

    fn finish_wave(&mut self, wave: &InviteWave, fatal: Option<&str>) {
        if let Some(err) = fatal {
            if wave.sent > 0 {
                let prefix = if wave.sent == 1 {
                    "Invited 1 friend. ".to_owned()
                } else {
                    format!("Invited {} friends. ", wave.sent)
                };
                self.note(&format!("{prefix}{err}"), true);
            } else {
                self.note(err, true);
            }
            return;
        }
        if wave.total == 0 {
            return;
        }
        if wave.total == 1 {
            let who = wave.single_name.as_deref().unwrap_or("Your friend");
            if wave.sent == 1 {
                self.note("Invite sent.", false);
            } else if wave.here == 1 {
                self.note(&format!("{who} is here or on the way."), false);
            } else if wave.offline == 1 {
                self.note(&format!("{who} is offline."), false);
            } else {
                self.note(&format!("Couldn’t invite {who}."), true);
            }
            return;
        }
        if wave.sent > 0 {
            let base = if wave.sent == 1 {
                "Invited 1 friend".to_owned()
            } else {
                format!("Invited {} friends", wave.sent)
            };
            let mut details = Vec::new();
            if wave.here > 0 {
                details.push(format!("{} here", wave.here));
            }
            if wave.offline > 0 {
                details.push(format!("{} offline", wave.offline));
            }
            if wave.failed > 0 {
                details.push(format!("{} failed", wave.failed));
            }
            let summary = if details.is_empty() {
                format!("{base}.")
            } else {
                format!("{base} ({}).", details.join(", "))
            };
            self.note(&summary, wave.failed > 0);
        } else if wave.failed > 0 {
            self.note("Couldn’t send party invites. Try again.", true);
        } else if wave.here > 0 && wave.offline == 0 {
            self.note("Everyone in your party is already here.", false);
        } else if wave.offline > 0 && wave.here == 0 {
            self.note("Everyone in your party is offline.", false);
        } else {
            self.note(
                &format!("{} already here, {} offline.", wave.here, wave.offline),
                false,
            );
        }
    }

    pub fn open(&mut self, link: Launch, reason: Reason) -> Result<(), &'static str> {
        if reason == Reason::Incoming && !self.cfg.party_enabled
            || matches!(reason, Reason::Home | Reason::Manual) && !self.cfg.home_enabled
        {
            return Err("Turn this feature on in Settings first.");
        }
        if self.opening.busy() {
            return Err("An instance is already opening.");
        }
        let Some(game) = self.game else {
            if !matches!(reason, Reason::Manual | Reason::Join) {
                return Err("Start VRChat first.");
            }
            self.reason = Some(reason);
            self.feedback = None;
            self.opening.start(async move {
                tokio::task::spawn_blocking(move || platform::open_vrchat_launch(&link))
                    .await
                    .map_err(|_| "Couldn’t start VRChat. Open VRChat first and try again.")?
                    .map_err(|_| "Couldn’t start VRChat. Open VRChat first and try again.")
            });
            return Ok(());
        };
        if self.session.in_room(&link) {
            return Err("You’re already in this instance.");
        }
        self.reason = Some(reason);
        let delay = match reason {
            Reason::Incoming => 300,
            Reason::Home => self.cfg.settle_delay_ms,
            Reason::Manual | Reason::Join => 0,
        };
        self.feedback = None;
        self.opening.start(async move {
            let mut processes = platform::ProcessMonitor::default();
            let url = link.url();
            for wait in [delay, 1500] {
                sleep(Duration::from_millis(wait)).await;
                if processes.refresh()?.0 != Some(game) {
                    return Err("VRChat closed.");
                }
                if pipe::write_checked(pipe::VRCHAT, &url, Duration::from_millis(2500), |client| {
                    platform::verify_pipe_server(client, game.pid)
                })
                .await
                .is_ok()
                {
                    return Ok(());
                }
            }
            Err("VRChat didn’t open the link. Try again in a world.")
        });
        Ok(())
    }

    pub fn cancel_open(&mut self) {
        self.opening.cancel();
        self.reason = None;
    }

    pub fn cancel_travel(&mut self) {
        self.inviting.cancel();
        self.wave = None;
        self.invite_states.clear();
        self.cancel_open();
        self.pending_action = None;
        self.feedback = None;
    }

    pub fn poll_log(&mut self) -> bool {
        let Some(tail) = &mut self.tail else {
            return false;
        };
        let batch = match tail.poll() {
            Ok(data) => {
                self.log_error = false;
                data
            }
            Err(_) => {
                if !self.log_error {
                    self.log_error = true;
                    self.log("WARN", "Can’t read the VRChat log. Retrying…");
                }
                return false;
            }
        };
        self.log_pending = batch.more;
        if batch.reset {
            self.cancel_travel();
            self.session.reset_log();
            self.log("INFO", "Attached to a VRChat log.");
        }
        let now = self.started.elapsed();
        for (line, seed) in batch.lines {
            let prev_room = self.session.room.clone();
            let generation = self.session.room_generation;
            let action = self.session.line(&line, &self.cfg, now, seed);
            if self.session.room_generation != generation {
                self.cancel_travel();
                if let Some(prev) = prev_room
                    && self
                        .session
                        .room
                        .as_ref()
                        .is_none_or(|cur| cur.link != prev.link)
                {
                    self.pulse.record_recent(&prev);
                }
                self.pulse.on_room_change(self.session.room.as_ref());
                if let Some(room) = self.session.room.as_ref() {
                    self.controls.broadcast_room(room);
                }
            }
            let current_arrived = self.wave.as_ref().is_some_and(|wave| {
                wave.automatic
                    && wave
                        .current
                        .as_ref()
                        .is_some_and(|id| self.session.is_present(id))
            });
            if current_arrived {
                self.inviting.cancel();
                if let Some(wave) = self.wave.as_mut()
                    && let Some(id) = wave.current.take()
                {
                    self.invite_states.insert(id, InviteOutcome::Here);
                    wave.here += 1;
                    wave.completed += 1;
                }
                self.advance_wave(false);
            }
            if self.auth.account.is_some() {
                match action {
                    Some(Action::Home) => self.pending_action = action,
                    Some(Action::Open(_)) if !matches!(self.pending_action, Some(Action::Home)) => {
                        self.pending_action = action;
                    }
                    Some(Action::Invite) if self.pending_action.is_none() => {
                        self.pending_action = action;
                    }
                    _ => {}
                }
            }
        }
        if batch.more {
            return true;
        }
        if self.auth.account.is_none() {
            self.pending_action = None;
            return false;
        }
        match self.pending_action.take() {
            Some(Action::Home) if self.cfg.home_enabled && self.cfg.redirect_home => {
                if let Some(home) = &self.cfg.home {
                    let _ = self.open(home.link.clone(), Reason::Home);
                }
            }
            Some(Action::Open(link)) if self.cfg.party_enabled && self.cfg.open_invites => {
                let _ = self.open(link, Reason::Incoming);
            }
            Some(Action::Invite) if self.session.auto_invite => {
                let _ = self.invite(true, None);
            }
            _ => {}
        }
        false
    }
}
