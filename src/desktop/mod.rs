mod account;
mod commands;
mod controls;
mod job;
mod lifecycle;
mod platform;
mod pulse;
mod steam;
mod storage;
mod travel;
mod tray;
mod update;
mod view;

use account::Auth;
use commands::{Inbox, Internal};
use job::Job;
use platform::{Game, ProcessMonitor};
use pulse::Pulse;
use std::{collections::BTreeMap, ffi::OsString, path::PathBuf, time::Duration};
use tauri::{AppHandle, Emitter, EventTarget, Manager, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use tokio::{
    sync::mpsc,
    time::{self, Instant},
};
use travel::{InviteOutcome, InviteWave};
use tray::Tray;
use update::Updates;
use view::Notice;
use vrctogether::{
    api::{Contact, Failure, FriendSnapshot, Invite, PipelineEvent},
    config::Settings,
    links::UserId,
    session::{Action, Session},
    tail::Tail,
    vdf::LAUNCH_FLAG,
};

enum Exit {
    Quit,
    Update,
}

struct Controller {
    app: AppHandle,
    config_path: PathBuf,
    log_dir: PathBuf,
    cfg: Settings,
    config_error: Option<&'static str>,
    startup: bool,
    launch_with_game: bool,
    watch_mode: bool,
    exit_with_game: bool,
    seen_game: bool,
    launch_started: Option<Instant>,
    launcher_child: Option<std::process::Child>,
    processes: ProcessMonitor,
    process_error: Option<&'static str>,
    game: Option<Game>,
    tail: Option<Tail>,
    log_error: bool,
    log_pending: bool,
    started: Instant,
    session: Session,
    pending_action: Option<Action>,
    auth: Auth,
    controls: controls::Controls,
    directory: Vec<Contact>,
    directory_loaded: bool,
    directory_fetched: Option<Instant>,
    directory_error: Option<String>,
    directory_job: Job<Result<Vec<FriendSnapshot>, Failure>>,
    pulse: Pulse,
    companion_rx: mpsc::Receiver<controls::CompanionSignal>,
    updates: Updates,
    feedback: Option<Notice>,
    last_send: Option<Instant>,
    last_wave_multi: bool,
    inviting: Job<Result<Invite, Failure>>,
    wave: Option<InviteWave>,
    invite_states: BTreeMap<UserId, InviteOutcome>,
    opening: Job<Result<(), &'static str>>,
    reason: Option<travel::Reason>,
    steam: Job<Result<steam::Outcome, &'static str>>,
    steam_idle: Option<Instant>,
    steam_checked: Option<Instant>,
    steam_message: Option<Notice>,
    exit: Option<Exit>,
}

impl Controller {
    fn new(app: AppHandle, dir: PathBuf, log_dir: PathBuf) -> Self {
        let updates = Updates::new(&app);
        let auth = Auth::open(updates.agent(), &dir);
        let mut session = Session::default();
        session.local_user = auth.account.as_ref().map(|(_, a)| a.id.clone());
        let config_path = dir.join("settings.json");
        let startup = app.autolaunch().is_enabled().unwrap_or(false);
        let launch_with_game = steam::launch_with_game_installed();
        let (companion_tx, companion_rx) = mpsc::channel(32);
        Self {
            app,
            config_path,
            log_dir: log_dir.clone(),
            cfg: Settings::default(),
            config_error: None,
            startup,
            launch_with_game,
            watch_mode: false,
            exit_with_game: !startup,
            seen_game: false,
            launch_started: None,
            launcher_child: None,
            processes: ProcessMonitor::default(),
            process_error: None,
            game: None,
            tail: None,
            log_error: false,
            log_pending: false,
            started: Instant::now(),
            session,
            pending_action: None,
            auth,
            controls: controls::Controls::new(&dir, log_dir, updates.agent(), companion_tx),
            directory: Vec::new(),
            directory_loaded: false,
            directory_fetched: None,
            directory_error: None,
            directory_job: Job::default(),
            pulse: Pulse::default(),
            companion_rx,
            updates,
            feedback: None,
            last_send: None,
            last_wave_multi: false,
            inviting: Job::default(),
            wave: None,
            invite_states: BTreeMap::new(),
            opening: Job::default(),
            reason: None,
            steam: Job::default(),
            steam_idle: None,
            steam_checked: None,
            steam_message: None,
            exit: None,
        }
    }

    pub(super) fn clear_directory(&mut self) {
        self.directory_job.cancel();
        self.directory.clear();
        self.directory_loaded = false;
        self.directory_fetched = None;
        self.directory_error = None;
        self.pulse.disconnect();
    }

    fn directory_done(
        &mut self,
        result: Result<Result<Vec<FriendSnapshot>, Failure>, &'static str>,
    ) {
        match result {
            Ok(Ok(snapshots)) => {
                self.pulse.seed_from_snapshots(&snapshots);
                self.directory = snapshots.into_iter().map(|s| s.contact).collect();
                self.directory_loaded = true;
                self.directory_fetched = Some(Instant::now());
                self.directory_error = None;
            }
            Ok(Err(err)) => {
                self.auth.failure(err);
                if self.auth.account.is_none() {
                    self.clear_directory();
                    self.session.auto_invite = false;
                }
                self.directory_error = Some(err.message());
            }
            Err(msg) => {
                self.directory_error = Some(msg.into());
            }
        }
    }

    fn on_companion_signal(&mut self, signal: controls::CompanionSignal) {
        match signal {
            controls::CompanionSignal::HomeSync {
                from_label,
                link,
                name,
            } => {
                if !self.cfg.home_enabled {
                    return;
                }
                let mut next = self.cfg.clone();
                let first = next.home.is_none();
                if next.add_home(link.location(), &name, true).is_ok() {
                    if first {
                        next.redirect_home = true;
                    }
                    if self.save(next).is_ok() {
                        self.note(&format!("Synced home from {from_label}."), false);
                    }
                }
            }
            controls::CompanionSignal::RoomFollow { from_label, link } => {
                if self.game.is_some()
                    && !self.session.in_room(&link)
                    && !self.opening.busy()
                    && self.open(link, travel::Reason::Join).is_ok()
                {
                    self.note(&format!("Following {from_label}."), false);
                }
            }
        }
    }

    fn on_pipeline_event(&mut self, event: PipelineEvent) {
        match event {
            PipelineEvent::Connected => {
                self.pulse.connected = true;
                if !self.pulse.seeded && !self.directory_job.busy() && self.cfg.party_enabled {
                    let _ = self.load_directory(false);
                }
            }
            PipelineEvent::Disconnected => {
                self.pulse.connected = false;
            }
            PipelineEvent::AuthError => {
                self.pulse.connected = false;
                self.auth.failure(Failure::Expired);
                if self.auth.account.is_none() {
                    self.clear_directory();
                    self.session.auto_invite = false;
                    self.cancel_invite();
                }
            }
            PipelineEvent::FriendPresence {
                id,
                name,
                presence,
                location,
                traveling,
            } => {
                self.pulse
                    .apply_presence(id.clone(), presence, location, traveling);
                if let Some(contact) = self.directory.iter_mut().find(|c| c.id == id) {
                    contact.presence = presence;
                    if let Some(display) = name {
                        contact.name = display;
                    }
                }
            }
            PipelineEvent::RequestInvite {
                id,
                sender,
                sender_name,
            } => {
                if self.cfg.party_enabled
                    && self.cfg.auto_accept_requests
                    && self.cfg.is_active_friend(&sender)
                    && self.local_account_id() != Some(&sender)
                    && !self.session.is_present(&sender)
                    && self
                        .session
                        .room
                        .as_ref()
                        .is_some_and(|room| !room.solo_home)
                    && self.pulse.should_auto_accept_request(id, &sender)
                    && self.invite(false, Some(sender)).is_ok()
                {
                    self.note(&format!("Invited {sender_name} on request."), false);
                }
            }
            PipelineEvent::InviteReceived {
                sender, location, ..
            } => {
                if self.cfg.party_enabled
                    && self.cfg.open_invites
                    && self.cfg.is_active_friend(&sender)
                    && self.game.is_some()
                    && !self.session.in_room(&location)
                    && !self.opening.busy()
                {
                    let _ = self.open(location, travel::Reason::Incoming);
                }
            }
            PipelineEvent::QueueReady {
                location,
                world_name,
            } => {
                if !self.session.in_room(&location) {
                    self.pulse.set_queue_ready(location, world_name);
                }
            }
        }
    }

    fn tick(&mut self, initial_quiet: &mut Option<bool>) {
        if self.cfg.auto_updates {
            self.updates.tick(&self.app);
        }
        let snapshot = self.processes.refresh();
        self.tick_session(snapshot, initial_quiet);
        self.check_auto_exit();
    }

    fn tick_session(
        &mut self,
        snapshot: Result<(Option<Game>, bool), &'static str>,
        initial_quiet: &mut Option<bool>,
    ) {
        let (game, steam) = match snapshot {
            Ok(snapshot) => snapshot,
            Err(message) => {
                self.process_error = Some(message);
                self.cancel_invite();
                self.steam_idle = None;
                return;
            }
        };
        self.process_error = None;
        let initial = initial_quiet.take();
        if self.game != game {
            if let Some(prev) = self.session.room.clone() {
                self.pulse.record_recent(&prev);
            }
            self.cancel_travel();
            self.game = game;
            self.log_error = false;
            self.last_send = None;
            self.last_wave_multi = false;
            self.session = Session::default();
            self.session.local_user = self.auth.account.as_ref().map(|(_, a)| a.id.clone());
            self.pulse.on_room_change(None);
            self.tail = game.map(|g| Tail::new(&self.log_dir, g.since, initial.is_some()));
            if game.is_some() {
                self.seen_game = true;
                self.launch_started = None;
                if (self.cfg.show_on_launch || self.auth.account.is_none())
                    && !initial.unwrap_or(false)
                {
                    platform::show(&self.app, self.auth.account.is_none());
                }
                self.log("INFO", "VRChat started. Automatic invites are off.");
            } else {
                if !self.auth.job.busy()
                    && self.auth.two_factor().is_none()
                    && self.auth.approval.is_none()
                    && self.auth.account.is_some()
                    && let Some(window) = self.app.get_webview_window("main")
                {
                    let _ = window.hide();
                }
                self.log("INFO", "VRChat closed.");
            }
        }
        let start = Instant::now();
        while self.poll_log() && start.elapsed() < Duration::from_millis(16) {}
        self.steam_tick(steam);
    }

    async fn run(
        mut self,
        mut rx: mpsc::Receiver<Inbox>,
        mut tray: Tray,
        watch: bool,
        quiet: bool,
        launch_with_game: bool,
        launcher_child: Option<std::process::Child>,
    ) {
        self.watch_mode = watch;
        self.exit_with_game = !self.startup && (launch_with_game || !watch);
        self.launch_started = (!self.startup && launch_with_game).then(Instant::now);
        self.launcher_child = launcher_child;
        self.refresh();
        self.auth.tick_verify();
        let mut initial_quiet = Some(quiet || (!watch && !launch_with_game));
        self.tick(&mut initial_quiet);
        if (!watch && !quiet && !launch_with_game)
            || (launch_with_game && !quiet && self.auth.account.is_none())
        {
            platform::show(&self.app, true);
        }
        let mut last = None;
        let mut interval = time::interval(Duration::from_millis(500));
        interval.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
        let mut checked = Instant::now();
        loop {
            if let Some(exit) = self.exit.take() {
                self.finish_exit(exit).await;
            }
            self.sync_controls();
            self.pulse
                .sync_connection(self.cfg.party_enabled, self.auth.account.as_ref());
            self.pulse.tick_room_info(
                self.session.room.as_ref(),
                self.auth.account.as_ref(),
                self.auth.ready().is_ok(),
            );
            let view = self.view();
            if last.as_ref() != Some(&view) {
                if tray.refresh(&view).is_err() {
                    self.log("WARN", "Couldn’t refresh the tray.");
                }
                let _ = self
                    .app
                    .emit_to(EventTarget::webview_window("main"), "state", &view);
                last = Some(view);
            }
            tokio::select! {
                _ = interval.tick() => {
                    if checked.elapsed() >= Duration::from_secs(5) {
                        self.refresh();
                        self.startup = self.app.autolaunch().is_enabled().unwrap_or(self.startup);
                        if self.startup {
                            self.set_exit_with_game(false);
                        }
                        self.launch_with_game = steam::launch_with_game_installed();
                        checked = Instant::now();
                    }
                    self.tick(&mut initial_quiet);
                    self.auth.tick_verify();
                },
                msg = rx.recv() => match msg { Some(msg) => self.on_inbox(msg), None => return },
                r = self.auth.job.finish() => {
                    let prev_id = self.local_account_id().cloned();
                    if let Some(warning) = self.auth.complete(r) {
                        self.log("WARN", warning);
                    }
                    let next_id = self.local_account_id().cloned();
                    if prev_id != next_id {
                        self.clear_directory();
                    }
                    if let Some(id) = next_id {
                        self.session.local_user.get_or_insert(id);
                    }
                },
                r = self.auth.verify_job.finish() => {
                    let prev_id = self.local_account_id().cloned();
                    if let Some(warning) = self.auth.complete_verify(r) {
                        self.log("WARN", warning);
                    }
                    let next_id = self.local_account_id().cloned();
                    if prev_id != next_id {
                        self.clear_directory();
                    }
                    if self.auth.account.is_none() {
                        self.session.auto_invite = false;
                        self.cancel_invite();
                    } else if let Some(id) = next_id {
                        self.session.local_user.get_or_insert(id);
                    }
                },
                signal = self.companion_rx.recv() => {
                    if let Some(signal) = signal {
                        self.on_companion_signal(signal);
                    }
                },
                event = Pulse::next_event(&mut self.pulse.pipeline) => {
                    if let Some(event) = event {
                        self.on_pipeline_event(event);
                    } else {
                        self.pulse.connected = false;
                    }
                },
                r = self.pulse.room_job.finish() => {
                    if let Some(err) = self.pulse.finish_room_info(self.session.room.as_ref(), r) {
                        self.auth.failure(err);
                        if self.auth.account.is_none() {
                            self.clear_directory();
                            self.session.auto_invite = false;
                            self.cancel_invite();
                        }
                    }
                },
                r = self.pulse.request_job.finish() => {
                    match r {
                        Ok(Ok((id, name))) => {
                            self.pulse.mark_asked(id);
                            self.note(&format!("Asked {name} for an invite."), false);
                        }
                        Ok(Err(err)) => {
                            self.auth.failure(err);
                            if self.auth.account.is_none() {
                                self.clear_directory();
                                self.session.auto_invite = false;
                                self.cancel_invite();
                            }
                            self.note(&err.message(), true);
                        }
                        Err(msg) => self.note(msg, true),
                    }
                },
                r = self.directory_job.finish() => self.directory_done(r),
                r = self.updates.job.finish() => self.updates.complete(r),
                r = self.inviting.finish() => self.sent(r),
                r = self.steam.finish() => self.steam_done(r),
                r = self.opening.finish() => {
                    self.reason = None;
                    let running = self.game.is_some();
                    match r.and_then(|v| v) {
                        Ok(()) => self.note(
                            if running {
                                "Confirm the instance in VRChat."
                            } else {
                                "Starting VRChat…"
                            },
                            false,
                        ),
                        Err(e) => self.note(e, true),
                    }
                }
            }
        }
    }
}

fn has(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn navigation_guard() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("navigation-guard")
        .on_navigation(|webview, url| controls::allowed(webview.label(), url))
        .build()
}

pub fn run() {
    let raw_args: Vec<OsString> = std::env::args_os().collect();
    let (launch_with_game, launcher_child) = lifecycle::maybe_spawn_wrapped_game(&raw_args);
    let args: Vec<_> = raw_args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let watch = has(&args, "--watch");
    let quiet = has(&args, "--quiet-initial");
    let launcher_cell = std::sync::Mutex::new(launcher_child);
    tauri::Builder::default()
        .plugin(navigation_guard())
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if has(&args, LAUNCH_FLAG) {
                if let Some(tx) = app.try_state::<commands::Sender>() {
                    let _ = tx.try_send(Inbox::Internal(Internal::AttachGameSession));
                }
            } else if !has(&args, "--watch") && !has(&args, "--quiet-initial") {
                platform::show(app, true);
            }
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .arg("--watch")
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::dispatch,
            controls::dispatch::avatar_controls
        ])
        .on_window_event(|window, event| {
            if window.label() == "main"
                && let WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                if let Some(tx) = window.app_handle().try_state::<commands::Sender>() {
                    let _ = tx.try_send(Inbox::Internal(Internal::WindowClose));
                } else {
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            let (tx, rx) = mpsc::channel(32);
            app.manage(tx.clone());
            let dir = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let logs = app
                .path()
                .home_dir()?
                .join(r"AppData\LocalLow\VRChat\VRChat");
            let tray = Tray::new(app.handle(), tx)?;
            let controller = Controller::new(app.handle().clone(), dir, logs);
            app.manage(controller.controls.clone());
            let child = launcher_cell.lock().ok().and_then(|mut g| g.take());
            tauri::async_runtime::spawn(controller.run(
                rx,
                tray,
                watch,
                quiet,
                launch_with_game,
                child,
            ));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("VRC Together could not start");
}
