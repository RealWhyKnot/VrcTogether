use super::{Controller, steam, travel::Reason, view::Notice};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    time::{Duration, SystemTime},
};
use tokio::time::Instant;
use vrctogether::config::Settings;

const UNREADABLE: &str = "Can’t read settings.json. Check folder permissions.";
pub(super) const DAMAGED: &str = "The settings file is damaged.";
const SAVE_ERROR: &str = "Couldn’t save settings. Check folder permissions.";

impl Controller {
    pub fn save(&mut self, next: Settings) -> Result<(), &'static str> {
        if self.steam.busy()
            && (next.home != self.cfg.home
                || next.pending_steam_user != self.cfg.pending_steam_user)
        {
            return Err("Wait for Steam to finish updating.");
        }
        if let Some((_, user)) = &self.auth.account {
            let had_self = self.cfg.friends.iter().any(|f| f.id == user.id);
            let has_self = next.friends.iter().any(|f| f.id == user.id);
            if has_self && !had_self {
                return Err("Choose a friend’s profile instead of your own.");
            }
        }
        next.validate()?;
        let disk = match Settings::load(&self.config_path) {
            Ok(disk) => disk,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Settings::default(),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                self.config_error = Some(DAMAGED);
                return Err(DAMAGED);
            }
            Err(_) => return Err(UNREADABLE),
        };
        if disk != self.cfg {
            self.configure(disk);
            return Err("Settings changed elsewhere. Try again.");
        }
        next.save(&self.config_path).map_err(|_| SAVE_ERROR)?;
        self.configure(next);
        Ok(())
    }

    pub fn repair(&mut self) -> Result<(), &'static str> {
        if self.config_error != Some(DAMAGED) || self.steam.busy() {
            return Err("Check the current settings and try again.");
        }
        let result = self.cfg.repair(&self.config_path);
        self.refresh();
        result.map_err(|_| "Couldn’t repair settings. Check the file and try again.")
    }

    fn configure(&mut self, next: Settings) {
        self.config_error = None;
        let friends_changed = self.cfg.friends != next.friends;
        if self.cfg.party_enabled && !next.party_enabled {
            self.session.auto_invite = false;
            self.inviting.cancel();
            self.wave = None;
            self.invite_states.clear();
            self.clear_directory();
            self.feedback = None;
            if matches!(
                self.pending_action,
                Some(super::Action::Invite | super::Action::Open(_))
            ) {
                self.pending_action = None;
            }
        }
        if friends_changed {
            self.invite_states
                .retain(|id, _| next.friends.iter().any(|f| f.id == *id));
            if !self.has_eligible_active(&next) {
                self.session.auto_invite = false;
            }
        }
        if self.cfg.home_enabled != next.home_enabled
            || self.cfg.home != next.home
            || self.cfg.redirect_home != next.redirect_home
        {
            self.session.cancel_home();
            if matches!(self.pending_action, Some(super::Action::Home)) {
                self.pending_action = None;
            }
            if self.reason != Some(Reason::Incoming) {
                self.cancel_open();
            }
        }
        if (!next.open_invites || !next.has_active_friends())
            && self.reason == Some(Reason::Incoming)
        {
            self.cancel_open();
        }
        if self.cfg.home != next.home
            || self.cfg.redirect_home != next.redirect_home
            || self.cfg.open_invites != next.open_invites
        {
            self.pending_action = None;
        }
        if self.cfg.auto_updates != next.auto_updates {
            self.updates.cancel();
        }
        if self.cfg.pending_steam_user != next.pending_steam_user
            || self.cfg.home_enabled != next.home_enabled
        {
            self.steam_message = None;
            self.steam_idle = None;
        }
        self.controls.enable(&self.app, next.avatars_enabled);
        self.cfg = next;
        if friends_changed {
            let cancel_current = self.wave.as_ref().is_some_and(|wave| {
                wave.current
                    .as_ref()
                    .is_some_and(|id| !self.cfg.is_active_friend(id))
            });
            if cancel_current {
                self.inviting.cancel();
                if let Some(wave) = self.wave.as_mut() {
                    wave.current = None;
                    wave.total = wave.total.saturating_sub(1);
                }
                self.advance_wave(false);
            }
        }
    }

    pub fn refresh(&mut self) {
        if self.steam.busy() {
            return;
        }
        match Settings::load(&self.config_path) {
            Ok(settings) => self.configure(settings),
            Err(e) if e.kind() == io::ErrorKind::NotFound => self.configure(Settings::default()),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => self.config_error = Some(DAMAGED),
            Err(_) => self.config_error = Some(UNREADABLE),
        }
    }

    pub fn steam_tick(&mut self, running: bool) {
        let (Some(user), Some(home)) = (self.cfg.pending_steam_user, self.cfg.home.as_ref()) else {
            return;
        };
        if !self.cfg.home_enabled
            || self.config_error.is_some()
            || self.steam.busy()
            || self.game.is_some()
            || (running && !steam::idle())
        {
            self.steam_idle = None;
            return;
        }
        if self.steam_idle.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(3)
            && self
                .steam_checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
        {
            if !Settings::load(&self.config_path).is_ok_and(|disk| disk == self.cfg) {
                self.refresh();
                return;
            }
            self.steam_checked = Some(Instant::now());
            self.steam_idle = None;
            self.steam.start(steam::apply(user, home.link.clone()));
        }
    }

    pub fn steam_done(
        &mut self,
        result: Result<Result<steam::Outcome, &'static str>, &'static str>,
    ) {
        let outcome = result.and_then(|r| r).and_then(|state| {
            if matches!(
                state,
                steam::Outcome::Applied | steam::Outcome::AppliedRestartFailed
            ) {
                let mut cfg = self.cfg.clone();
                cfg.pending_steam_user = None;
                self.save(cfg)?;
            }
            Ok(state)
        });
        self.steam_message = match outcome {
            Ok(steam::Outcome::Applied) => Some(Notice {
                text: "Steam launch options updated.".into(),
                error: false,
            }),
            Ok(steam::Outcome::AppliedRestartFailed) => Some(Notice {
                text: steam::restart_failed_message().into(),
                error: true,
            }),
            Ok(steam::Outcome::Busy) => None,
            Err(msg) => Some(Notice {
                text: msg.into(),
                error: true,
            }),
        };
    }

    pub fn note(&mut self, text: &str, error: bool) {
        self.log(if error { "WARN" } else { "INFO" }, text);
        self.feedback = Some(Notice {
            text: text.into(),
            error,
        });
    }

    pub fn log(&self, level: &str, text: &str) {
        let path = self.config_path.with_file_name("desktop.log");
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if !meta.is_file() {
                return;
            }
            if meta.len() > 65536 && fs::rename(&path, path.with_extension("log.old")).is_err() {
                return;
            }
        }
        if let Ok(mut out) = OpenOptions::new().append(true).create(true).open(path) {
            let time = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let clean: String = text
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let _ = writeln!(out, "{time} [{level}] {clean}");
        }
    }
}
