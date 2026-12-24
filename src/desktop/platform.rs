use std::{
    ffi::OsStr,
    io,
    os::windows::io::AsRawHandle,
    time::{Duration, SystemTime},
};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
use tauri::{AppHandle, Manager};
use tokio::net::windows::named_pipe::NamedPipeClient;
use windows_sys::Win32::{
    System::Pipes::GetNamedPipeServerProcessId,
    UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindowAsync},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Game {
    pub pid: u32,
    pub since: SystemTime,
}

pub fn processes(system: &mut System) -> (Option<Game>, bool) {
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().without_tasks(),
    );
    running(
        system
            .processes()
            .values()
            .map(|p| (p.name(), p.pid().as_u32(), p.start_time())),
    )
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
