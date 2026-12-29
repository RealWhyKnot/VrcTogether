use std::{
    ffi::{OsStr, OsString},
    io,
    os::windows::{ffi::OsStrExt, io::AsRawHandle},
    time::{Duration, SystemTime},
};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
use tauri::{AppHandle, Manager};
use tokio::net::windows::named_pipe::NamedPipeClient;
use url::Url;
use vrctogether::links::Launch;
use windows_registry::CURRENT_USER;
use windows_sys::Win32::{
    System::Pipes::GetNamedPipeServerProcessId,
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{SW_SHOWNOACTIVATE, SW_SHOWNORMAL, ShowWindowAsync},
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Game {
    pub pid: u32,
    pub since: SystemTime,
}

const PROCESS_ERROR: &str = "Couldn’t check running apps.";

#[derive(Default)]
pub struct ProcessMonitor(Option<System>);

impl ProcessMonitor {
    pub fn refresh(&mut self) -> Result<(Option<Game>, bool), &'static str> {
        let system = match &mut self.0 {
            Some(system) => system,
            None => self.0.insert(System::new().map_err(|_| PROCESS_ERROR)?),
        };
        let count = system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().without_tasks(),
        );
        if count == 0 {
            return Err(PROCESS_ERROR);
        }
        snapshot(system)
    }
}

pub(super) fn snapshot(system: &System) -> Result<(Option<Game>, bool), &'static str> {
    if system
        .process(sysinfo::Pid::from_u32(std::process::id()))
        .is_none()
    {
        return Err(PROCESS_ERROR);
    }
    Ok(running(
        system
            .processes()
            .values()
            .map(|p| (p.name(), p.pid().as_u32(), p.start_time())),
    ))
}

pub(super) fn running<'process>(
    processes: impl Iterator<Item = (&'process OsStr, u32, u64)>,
) -> (Option<Game>, bool) {
    let mut latest = None;
    let mut steam = false;
    for (name, pid, started) in processes {
        if name.as_encoded_bytes().eq_ignore_ascii_case(b"VRChat.exe") {
            latest = latest.max(Some((started, pid)));
        } else if name.as_encoded_bytes().eq_ignore_ascii_case(b"steam.exe") {
            steam = true;
        }
    }
    let game = latest.map(|(started, pid)| Game {
        pid,
        since: SystemTime::UNIX_EPOCH + Duration::from_secs(started.saturating_sub(2)),
    });
    (game, steam)
}

pub fn verify_pipe_server(pipe: &NamedPipeClient, expected_pid: u32) -> io::Result<()> {
    let mut server_pid: u32 = 0;
    // SAFETY: `pipe` owns an open Windows named pipe handle for the duration of this call, and `server_pid` is a valid aligned out-pointer.
    let ok =
        unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle().cast(), &raw mut server_pid) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if server_pid != expected_pid {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Named pipe is not owned by VRChat.",
        ));
    }
    Ok(())
}

pub fn show(app: &AppHandle, focus: bool) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if focus {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    } else if let Ok(handle) = window.hwnd()
        && !handle.0.is_null()
    {
        // SAFETY: `handle.0` is a non-null HWND obtained from the live Tauri window.
        unsafe {
            ShowWindowAsync(handle.0, SW_SHOWNOACTIVATE);
        }
    }
}

fn shell_open(target_str: &str) -> bool {
    let verb: Vec<u16> = OsStr::new("open").encode_wide().chain([0]).collect();
    let target: Vec<u16> = OsString::from(target_str)
        .encode_wide()
        .chain([0])
        .collect();
    // SAFETY: `verb` and `target` are NUL-terminated UTF-16 strings kept alive for the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result.addr() > 32
}

pub const SUPPORT_URL: &str = "https://whyknot.dev/supporters";

pub fn open_support() -> io::Result<()> {
    if !shell_open(SUPPORT_URL) {
        return Err(io::Error::other("Could not open browser."));
    }
    Ok(())
}

pub fn open_external(url: &Url) -> io::Result<()> {
    if url.scheme() != "https"
        || url.host_str() != Some("vrchat.com")
        || url.path() != "/home/device"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.as_str().contains('\0')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Unsupported sign-in address.",
        ));
    }
    if !shell_open(url.as_str()) {
        return Err(io::Error::other("Could not open browser."));
    }
    Ok(())
}

pub fn open_vrchat_launch(launch: &Launch) -> io::Result<()> {
    let uri = launch.url();
    if !uri.starts_with("vrchat://launch?")
        || uri
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '\\'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid VRChat launch link.",
        ));
    }
    if shell_open(&uri) {
        return Ok(());
    }
    let has_steam = CURRENT_USER
        .open(r"Software\Valve\Steam")
        .and_then(|k| k.get_string("SteamPath"))
        .is_ok();
    if has_steam && shell_open(&format!("steam://rungameid/438100//--url={uri}")) {
        return Ok(());
    }
    Err(io::Error::other(
        "Couldn’t start VRChat. Open VRChat first and try again.",
    ))
}
