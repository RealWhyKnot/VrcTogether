use super::{Controller, Exit};
use std::{ffi::OsString, path::Path, process::Child, time::Duration};
use tauri::Manager;
use tokio::time::Instant;
use vrctogether::vdf::LAUNCH_FLAG;

const LAUNCH_GRACE: Duration = Duration::from_secs(90);

fn is_same_exe(candidate: &Path, current: &Path) -> bool {
    if let (Ok(a), Ok(b)) = (
        std::fs::canonicalize(candidate),
        std::fs::canonicalize(current),
    ) {
        return a == b;
    }
    let normalize = |p: &Path| p.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    normalize(candidate) == normalize(current)
}

pub(super) fn maybe_spawn_wrapped_game(args: &[OsString]) -> (bool, Option<Child>) {
    let Some(pos) = args
        .iter()
        .skip(1)
        .position(|a| a.eq_ignore_ascii_case(LAUNCH_FLAG))
    else {
        return (false, None);
    };
    let rest = &args[pos + 2..];
    let Some((game_exe, game_args)) = rest.split_first() else {
        return (true, None);
    };
    let exe_path = Path::new(game_exe);
    if std::env::current_exe()
        .ok()
        .is_some_and(|me| is_same_exe(exe_path, &me))
    {
        return (true, None);
    }
    let child = std::process::Command::new(game_exe)
        .args(game_args)
        .spawn()
        .ok();
    (true, child)
}

impl Controller {
    fn can_auto_exit(&self) -> bool {
        !self.startup
            && self.game.is_none()
            && !self.steam.busy()
            && self.cfg.pending_steam_user.is_none()
            && !self.auth.job.busy()
            && self.auth.two_factor().is_none()
            && self.auth.approval.is_none()
            && !self.controls.has_guest_session()
    }

    pub(super) fn on_window_close(&mut self) {
        let stay_in_tray = self.steam.busy()
            || self.cfg.pending_steam_user.is_some()
            || (self.auth.account.is_some()
                && (self.game.is_some() || self.controls.active() || self.startup));
        if stay_in_tray {
            if let Some(window) = self.app.get_webview_window("main") {
                let _ = window.hide();
            }
        } else {
            self.exit = Some(Exit::Quit);
        }
    }

    pub(super) fn set_exit_with_game(&mut self, enabled: bool) {
        let next = enabled && !self.startup;
        if next && !self.exit_with_game && self.game.is_none() {
            self.seen_game = false;
        }
        self.exit_with_game = next;
        if !next {
            self.launch_started = None;
        }
    }

    pub(super) fn on_attach_game_session(&mut self) {
        if self.startup {
            self.set_exit_with_game(false);
            return;
        }
        if self.game.is_none() {
            self.seen_game = false;
            self.launch_started = Some(Instant::now());
        }
        self.exit_with_game = true;
    }

    pub(super) fn check_auto_exit(&mut self) {
        if self.exit.is_some() {
            return;
        }
        if self.startup {
            self.set_exit_with_game(false);
            return;
        }
        if let Some(child) = self.launcher_child.as_mut()
            && child.try_wait().is_ok_and(|status| status.is_some())
        {
            self.launcher_child = None;
        }
        if self.seen_game && self.exit_with_game && self.can_auto_exit() {
            self.log("INFO", "VRChat closed. Exiting VRC Together.");
            self.exit = Some(Exit::Quit);
            return;
        }
        if let Some(started) = self.launch_started
            && !self.seen_game
            && self.exit_with_game
            && self.launcher_child.is_none()
            && started.elapsed() >= LAUNCH_GRACE
            && self.auth.account.is_some()
            && self.can_auto_exit()
        {
            self.log("INFO", "VRChat didn’t start. Exiting VRC Together.");
            self.exit = Some(Exit::Quit);
        }
    }
}
