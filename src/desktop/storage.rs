use super::{Controller, steam, travel::Reason, view::Notice};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::{Duration, SystemTime},
};
use vrctogether::vdf::{HomeOp, SteamOptions, WrapperOp};

const LOG_MAX_BYTES: u64 = 2 * 1024 * 1024;
const LOG_MAX_BACKUPS: usize = 3;
static LOG_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogBuildChannel {
    Dev,
    Beta,
    Release,
}

pub fn log_build_channel_for(
    explicit: Option<&str>,
    build_version: Option<&str>,
    pkg_version: &str,
    debug: bool,
) -> LogBuildChannel {
    match explicit {
        Some("dev") => LogBuildChannel::Dev,
        Some("beta") => LogBuildChannel::Beta,
        Some("release") => LogBuildChannel::Release,
        _ if debug => LogBuildChannel::Dev,
        _ if build_version.is_some_and(|version| version.contains("-beta"))
            || pkg_version.contains("-beta") =>
        {
            LogBuildChannel::Beta
        }
        _ => LogBuildChannel::Release,
    }
}

pub fn log_build_channel() -> LogBuildChannel {
    log_build_channel_for(
        option_env!("VRCTOGETHER_CHANNEL"),
        option_env!("VRC_TOGETHER_VERSION"),
        env!("CARGO_PKG_VERSION"),
        cfg!(debug_assertions),
    )
}

pub fn is_desktop_log_enabled(channel: LogBuildChannel, env_override: Option<&str>) -> bool {
    let normalized = env_override.map(str::trim).map(str::to_ascii_lowercase);
    match channel {
        LogBuildChannel::Dev => true,
        LogBuildChannel::Beta => {
            !matches!(normalized.as_deref(), Some("0" | "false" | "off" | "no"))
        }
        LogBuildChannel::Release => {
            matches!(normalized.as_deref(), Some("1" | "true" | "on" | "yes"))
        }
    }
}

fn log_backup_path(path: &Path, index: usize) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}

pub fn append_rotating_log(
    path: &Path,
    level: &str,
    text: &str,
    max_bytes: u64,
    max_backups: usize,
) {
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let clean: String = text
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let formatted = format!("{time} [{level}] {clean}\n");
    let incoming = u64::try_from(formatted.len()).unwrap_or(u64::MAX);
    let _guard = LOG_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    if let Ok(meta) = fs::symlink_metadata(path) {
        if !meta.is_file() {
            return;
        }
        if meta.len() > 0 && meta.len().saturating_add(incoming) > max_bytes {
            if max_backups == 0 {
                if fs::remove_file(path).is_err() {
                    return;
                }
            } else {
                let oldest = log_backup_path(path, max_backups);
                if oldest.exists() {
                    let _ = fs::remove_file(&oldest);
                }
                for index in (1..max_backups).rev() {
                    let source = log_backup_path(path, index);
                    if source.exists() {
                        let _ = fs::rename(&source, log_backup_path(path, index + 1));
                    }
                }
                if fs::rename(path, log_backup_path(path, 1)).is_err() {
                    return;
                }
            }
        }
    }
    if let Ok(mut out) = OpenOptions::new().append(true).create(true).open(path) {
        let _ = out.write_all(formatted.as_bytes());
    }
}
use tokio::time::Instant;
use vrctogether::config::Settings;

const UNREADABLE: &str = "Can’t read settings.json. Check folder permissions.";
pub(super) const DAMAGED: &str = "The settings file is damaged.";
const SAVE_ERROR: &str = "Couldn’t save settings. Check folder permissions.";

impl Controller {
    pub fn save(&mut self, next: Settings) -> Result<(), &'static str> {
        if self.steam.busy()
            && (next.home != self.cfg.home
                || next.pending_steam_user != self.cfg.pending_steam_user
                || next.pending_steam_home != self.cfg.pending_steam_home
                || next.pending_steam_clear_home != self.cfg.pending_steam_clear_home
                || next.pending_steam_launch != self.cfg.pending_steam_launch)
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
            || self.cfg.pending_steam_home != next.pending_steam_home
            || self.cfg.pending_steam_clear_home != next.pending_steam_clear_home
            || self.cfg.pending_steam_launch != next.pending_steam_launch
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
        let Some(user) = self.cfg.pending_steam_user else {
            return;
        };
        let home = if self.cfg.pending_steam_clear_home {
            Some(HomeOp::Clear)
        } else if self.cfg.pending_steam_home && self.cfg.home_enabled {
            self.cfg.home.as_ref().map(|h| HomeOp::Set(h.link.clone()))
        } else {
            None
        };
        let wrapper = match self.cfg.pending_steam_launch {
            Some(true) => match steam::current_exe() {
                Ok(exe) => Some(WrapperOp::Set(exe)),
                Err(msg) => {
                    self.steam_message = Some(Notice {
                        text: msg.into(),
                        error: true,
                    });
                    return;
                }
            },
            Some(false) => Some(WrapperOp::Clear),
            None => None,
        };
        if home.is_none() && wrapper.is_none() {
            return;
        }
        if self.config_error.is_some()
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
            self.steam
                .start(steam::apply(user, SteamOptions { home, wrapper }));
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
                cfg.clear_pending_steam();
                self.save(cfg)?;
                self.steam_state = steam::installed_state();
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
        let env_override = std::env::var("VRCTOGETHER_LOG").ok();
        if !is_desktop_log_enabled(log_build_channel(), env_override.as_deref()) {
            return;
        }
        let path = self.config_path.with_file_name("desktop.log");
        append_rotating_log(&path, level, text, LOG_MAX_BYTES, LOG_MAX_BACKUPS);
    }
}
