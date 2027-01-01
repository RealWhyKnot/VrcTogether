use super::platform::ProcessMonitor;
use std::{
    path::{Component, Path, PathBuf, Prefix},
    process::Stdio,
    time::Duration,
};
use tokio::{
    process::Command,
    task,
    time::{Instant, sleep},
};
use vrctogether::vdf::{self, SteamOptions};
use windows_registry::CURRENT_USER;

const REGISTRY: &str = r"Software\Valve\Steam";
const UNAVAILABLE: &str = "Start Steam and sign in, then try again.";
const RETRY: &str = "Couldn’t update Steam. Check the file and try again.";
const STOPPED: &str = "Steam didn’t restart. Open Steam to continue.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InstalledState {
    pub launch_with_game: bool,
    pub home_link: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    Busy,
    AppliedRestartFailed,
}

pub fn active_user() -> Result<u32, &'static str> {
    CURRENT_USER
        .open(r"Software\Valve\Steam\ActiveProcess")
        .and_then(|k| k.get_u32("ActiveUser"))
        .ok()
        .filter(|id| *id > 0)
        .ok_or(UNAVAILABLE)
}

fn is_local_disk_path(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))
    )
}

fn install(user: u32) -> Result<(PathBuf, PathBuf), &'static str> {
    let root = CURRENT_USER
        .open(REGISTRY)
        .and_then(|k| k.get_string("SteamPath"))
        .map(PathBuf::from)
        .map_err(|_| UNAVAILABLE)?;
    if !root.is_absolute() || !is_local_disk_path(&root) {
        return Err(UNAVAILABLE);
    }
    let exe = root.join("steam.exe");
    let path = root
        .join("userdata")
        .join(user.to_string())
        .join("config")
        .join("localconfig.vdf");
    let exe_ok = std::fs::symlink_metadata(&exe).is_ok_and(|m| m.is_file());
    let cfg_ok = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
    if !exe_ok || !cfg_ok {
        return Err(UNAVAILABLE);
    }
    Ok((exe, path))
}

pub fn idle() -> bool {
    CURRENT_USER
        .open(REGISTRY)
        .and_then(|k| k.get_u32("RunningAppID"))
        .is_ok_and(|id| id == 0)
}

fn start(exe: &Path, arg: &str) -> Result<(), &'static str> {
    Command::new(exe)
        .arg(arg)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|_| RETRY)?;
    Ok(())
}

async fn stop(exe: &Path, processes: &mut ProcessMonitor) -> Result<bool, &'static str> {
    start(exe, "-shutdown")?;
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        sleep(Duration::from_millis(500)).await;
        let Ok((game, steam)) = processes.refresh() else {
            continue;
        };
        if !steam {
            sleep(Duration::from_secs(1)).await;
            return Ok(true);
        }
        if game.is_some() || !idle() {
            return Ok(false);
        }
    }
    Err("Steam is still open. Close Steam to finish.")
}

pub fn current_exe() -> Result<PathBuf, &'static str> {
    let exe = std::env::current_exe().map_err(|_| RETRY)?;
    if !exe.is_absolute() || !is_local_disk_path(&exe) {
        return Err(RETRY);
    }
    Ok(exe)
}

pub fn installed_state() -> InstalledState {
    let Ok(user) = active_user() else {
        return InstalledState::default();
    };
    let Ok((_, path)) = install(user) else {
        return InstalledState::default();
    };
    if let Ok(exe) = current_exe() {
        return vdf::inspect_installed(&path, &exe)
            .map(|opts| InstalledState {
                launch_with_game: opts.wrapper,
                home_link: opts.home_link,
            })
            .unwrap_or_default();
    }
    InstalledState {
        launch_with_game: false,
        home_link: vdf::is_home_link_installed(&path).unwrap_or(false),
    }
}

pub async fn apply(user: u32, options: SteamOptions) -> Result<Outcome, &'static str> {
    let (exe, path) = install(user)?;
    let check_path = path.clone();
    let check_options = options.clone();
    let needs =
        task::spawn_blocking(move || vdf::needs_options_change(&check_path, &check_options))
            .await
            .map_err(|_| RETRY)?
            .map_err(|_| RETRY)?;
    if !needs {
        return Ok(Outcome::Applied);
    }
    let mut processes = ProcessMonitor::default();
    let (game, running) = processes.refresh()?;
    if game.is_some() || (running && (!idle() || active_user()? != user)) {
        return Ok(Outcome::Busy);
    }
    if running && !stop(&exe, &mut processes).await? {
        return Ok(Outcome::Busy);
    }
    let (game, steam) = match processes.refresh() {
        Ok(snapshot) => snapshot,
        Err(message) => {
            if running {
                start(&exe, "-silent").map_err(|_| STOPPED)?;
            }
            return Err(message);
        }
    };
    let result = if game.is_some() || steam {
        Ok(Outcome::Busy)
    } else {
        task::spawn_blocking(move || vdf::apply_options(&path, &options))
            .await
            .map_err(|_| RETRY)?
            .map(|_| Outcome::Applied)
            .map_err(|_| RETRY)
    };
    if running && !steam && start(&exe, "-silent").is_err() {
        return match result {
            Ok(Outcome::Applied) => Ok(Outcome::AppliedRestartFailed),
            Err(err) => Err(err),
            Ok(_) => Err(STOPPED),
        };
    }
    result
}

pub fn restart_failed_message() -> &'static str {
    STOPPED
}
