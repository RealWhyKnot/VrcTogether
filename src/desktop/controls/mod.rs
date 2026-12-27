mod catalog;
mod guest;
mod menu;
mod owner;
mod previews;
mod protocol;
mod public;
mod remember;
mod transport;

use super::{Controller, account, platform};
use protocol::{Action, Event, Interface, Revocation};
use remember::{Link, Store};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{
    AppHandle, Emitter, EventTarget, Manager, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use tokio::{sync::mpsc, task::JoinHandle};
use vrctogether::{
    api::{Account, Api},
    links::UserId,
    osc::{self, Endpoint},
};
use zeroize::Zeroizing;

const RELAY: &str = "wss://whyknot.dev/api/vrctogether/ws";
const WINDOW: &str = "avatars";
const CLOSED: &str = "Open Avatar controls again.";
const DISABLED: &str = "Turn on Avatar controls in Settings first.";

#[derive(Clone)]
pub(super) struct Controls(Arc<Mutex<Inner>>);

struct Inner {
    enabled: bool,
    store: Store,
    log_dir: PathBuf,
    user: Option<UserId>,
    agent: Option<String>,
    opened: bool,
    epoch: u32,
    endpoint: Option<Endpoint>,
    account: Option<(Api, Account)>,
    game: Option<platform::Game>,
    launch: u32,
    worker: Option<Worker>,
}

enum Start {
    Host,
    Edit(Arc<Link>),
    Join(Zeroizing<String>, bool),
    Resume(Arc<Link>),
}

struct Worker {
    sharing: Arc<AtomicBool>,
    owner: bool,
    permission: Revocation,
    commands: mpsc::Sender<Action>,
    task: JoinHandle<()>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.permission.stop();
        self.task.abort();
    }
}

#[derive(Clone, Serialize)]
pub(crate) struct Context {
    epoch: u32,
    running: bool,
    seconds: u64,
    launch: u32,
    available: bool,
    verified: bool,
    account: Option<String>,
    saved: Option<&'static str>,
    ready: bool,
    access: Option<AccessSummary>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AccessSummary {
    toggles: usize,
    all_toggles: bool,
    avatars: usize,
    owned: bool,
    public: protocol::PublicAccess,
}

#[derive(Clone, Serialize)]
struct Envelope<'event> {
    epoch: u32,
    #[serde(flatten)]
    event: &'event Event,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Command {
    Snapshot,
    Status,
    SignIn,
    Host,
    Join { code: String, remember: bool },
    Resume,
    Edit,
    Forget,
    Send { action: Action },
    Stop,
}

impl Inner {
    fn context(&self) -> Context {
        let (saved, ready, access) = match self.store.link() {
            Ok(Some(link)) => match &link.access {
                Some(access) => (
                    Some("owner"),
                    self.endpoint.is_some() && link.check(self.user.as_ref()).is_ok(),
                    Some(AccessSummary {
                        toggles: access.toggle_count(),
                        all_toggles: access.all_toggles,
                        avatars: access.avatars.len(),
                        owned: access.allows_owned(),
                        public: access.public,
                    }),
                ),
                None => (Some("guest"), true, None),
            },
            Ok(None) => (None, false, None),
            Err(_) => (Some("invalid"), false, None),
        };
        Context {
            saved,
            ready,
            access,
            epoch: self.epoch,
            running: self.game.is_some(),
            seconds: protocol::DURATION.as_secs(),
            launch: self.launch,
            available: self.endpoint.is_some(),
            verified: self.user.is_some(),
            account: self.account.as_ref().map(|(_, a)| a.display_name.clone()),
        }
    }

    fn stop(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.worker = None;
    }

    fn start(&mut self, app: AppHandle, mode: Start) -> Result<(), String> {
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| !worker.task.is_finished())
        {
            return Err("End your current session first.".into());
        }
        let endpoint = self.endpoint;
        let owner = match &mode {
            Start::Edit(link) | Start::Resume(link) => {
                link.check(self.user.as_ref())?;
                if matches!(mode, Start::Edit(_)) && link.access.is_none() {
                    return Err(CLOSED.into());
                }
                link.access.is_some()
            }
            _ if self.store.link()?.is_some() => {
                return Err("Forget the saved friend before pairing again.".into());
            }
            Start::Host => true,
            Start::Join(..) => false,
        };
        if owner && endpoint.is_none() {
            return Err(osc::NO_OSC.into());
        }
        self.stop();
        let account = self
            .account
            .as_ref()
            .filter(|_| owner)
            .map(|(api, user)| (api.clone(), user.id.clone()));
        let epoch = self.epoch;
        let (commands, actions) = mpsc::channel(32);
        let (events, mut output) = mpsc::channel(64);
        let permission = Revocation::default();
        let agent = self.agent.clone();
        let sharing = Arc::new(AtomicBool::new(matches!(mode, Start::Resume(_))));
        let active = sharing.clone();
        let mut ui = Interface {
            store: self.store.clone(),
            log_dir: self.log_dir.clone(),
            user: self.user.clone(),
            actions,
            events,
            permission: permission.clone(),
        };
        let task = tokio::spawn(async move {
            let session = async {
                match mode {
                    Start::Join(code, remember) => guest::run(RELAY, code, remember, &mut ui).await,
                    Start::Host => {
                        owner::run(RELAY, endpoint.ok_or(osc::NO_OSC)?, account, &mut ui).await
                    }
                    Start::Edit(link) => {
                        owner::edit(endpoint.ok_or(osc::NO_OSC)?, account, link, &mut ui).await
                    }
                    Start::Resume(link) if owner => {
                        owner::resume(
                            RELAY,
                            endpoint.ok_or(osc::NO_OSC)?,
                            account,
                            agent,
                            link,
                            &mut ui,
                        )
                        .await
                    }
                    Start::Resume(link) => guest::resume(RELAY, link.secret, &mut ui).await,
                }
            };
            tokio::pin!(session);
            loop {
                let event = tokio::select! {
                    result = &mut session => Event::End { message: result.err().unwrap_or_default() },
                    Some(event) = output.recv() => event,
                };
                if matches!(
                    event,
                    Event::Invite { .. }
                        | Event::Confirm { .. }
                        | Event::Control { .. }
                        | Event::Choose { live: true, .. }
                ) {
                    active.store(true, Ordering::Relaxed);
                }
                if app
                    .emit_to(
                        EventTarget::webview_window(WINDOW),
                        "avatar-event",
                        Envelope {
                            epoch,
                            event: &event,
                        },
                    )
                    .is_err()
                    || matches!(event, Event::End { .. })
                {
                    return;
                }
            }
        });
        self.worker = Some(Worker {
            sharing,
            owner,
            permission,
            commands,
            task,
        });
        Ok(())
    }
}

impl Controls {
    pub(super) fn new(dir: &Path, log_dir: PathBuf, agent: Option<String>) -> Self {
        Self(Arc::new(Mutex::new(Inner {
            enabled: true,
            store: Store::open(dir),
            log_dir,
            user: None,
            agent,
            opened: false,
            epoch: 0,
            endpoint: None,
            account: None,
            game: None,
            launch: 0,
            worker: None,
        })))
    }

    pub(super) fn enable(&self, app: &AppHandle, enabled: bool) {
        let Ok(mut inner) = self.0.lock() else { return };
        if enabled == inner.enabled {
            return;
        }
        inner.enabled = enabled;
        inner.opened = false;
        if !enabled {
            inner.stop();
            inner.account = None;
            inner.user = None;
            inner.endpoint = None;
            drop(inner);
            if let Some(window) = app.get_webview_window(WINDOW) {
                let _ = window.destroy();
            }
        }
    }

    pub(super) fn active(&self) -> bool {
        self.0.lock().is_ok_and(|state| {
            state.worker.as_ref().is_some_and(|worker| {
                worker.sharing.load(Ordering::Relaxed) && !worker.task.is_finished()
            })
        })
    }

    pub(super) fn stop_closing(&self) {
        if let Ok(mut inner) = self.0.lock() {
            inner.stop();
        }
    }

    pub(super) fn stop(&self, app: &AppHandle) {
        if let Ok(mut inner) = self.0.lock() {
            inner.stop();
            let context = inner.context();
            drop(inner);
            let _ = app.emit_to(
                EventTarget::webview_window(WINDOW),
                "avatar-context",
                context,
            );
        }
    }
}

impl Controller {
    pub(super) fn sync_controls(&self) {
        if !self.cfg.avatars_enabled || self.config_error.is_some() {
            self.controls.enable(&self.app, false);
            return;
        }
        let Ok(mut inner) = self.controls.0.lock() else {
            return;
        };
        let new_game = self.game != inner.game;
        let endpoint = self
            .game
            .filter(|_| self.process_error.is_none() && !self.log_error && !self.log_pending)
            .and_then(|game| self.session.osc.endpoint(game.pid));
        let user = self.session.verified_user();
        let signed_in = self
            .auth
            .account
            .as_ref()
            .filter(|(_, account)| Some(&account.id) == user);
        let auth_changed =
            signed_in.map(|(_, user)| &user.id) != inner.account.as_ref().map(|(_, user)| &user.id);
        let name_changed = signed_in.map(|(_, user)| &user.display_name)
            != inner.account.as_ref().map(|(_, user)| &user.display_name);
        let device_changed = new_game || endpoint != inner.endpoint || user != inner.user.as_ref();
        let changed = device_changed || auth_changed || name_changed;
        if inner
            .worker
            .as_ref()
            .is_some_and(|w| w.owner && (device_changed || auth_changed))
        {
            inner.stop();
        }
        if new_game && self.game.is_some() {
            inner.launch = inner.launch.wrapping_add(1);
            inner.opened = false;
        }
        if !changed && inner.opened {
            return;
        }
        inner.user = user.cloned();
        inner.account = signed_in.cloned();
        inner.game = self.game;
        inner.endpoint = endpoint;
        let context = inner.context();
        let open = !inner.opened && context.ready;
        inner.opened |= open || context.saved.is_none();
        drop(inner);
        if open && self.app.get_webview_window(WINDOW).is_none() {
            open_window(&self.app, false);
        }
        if !changed {
            return;
        }
        let _ = self.app.emit_to(
            EventTarget::webview_window(WINDOW),
            "avatar-context",
            context,
        );
    }
}

pub(super) fn allowed(label: &str, url: &url::Url) -> bool {
    account::allowed_main_url(url)
        && url.query().is_none()
        && url.fragment().is_none()
        && match label {
            "main" => matches!(url.path(), "/" | "/index.html"),
            WINDOW => url.path() == "/avatars.html",
            _ => false,
        }
}

#[tauri::command]
pub(crate) async fn open_controls(window: WebviewWindow) -> Result<(), &'static str> {
    if window.label() != "main" || !window.url().is_ok_and(|url| allowed("main", &url)) {
        return Err(CLOSED);
    }
    show_window(window.app_handle(), true)
}

pub(super) fn open_window(app: &AppHandle, focus: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if show_window(&app, focus).is_err() {
            platform::show(&app, false);
        }
    });
}

fn show_window(app: &AppHandle, focus: bool) -> Result<(), &'static str> {
    let state = app.state::<Controls>();
    if !state.0.lock().map_err(|_| CLOSED)?.enabled {
        return Err(DISABLED);
    }
    let controls = match app.get_webview_window(WINDOW) {
        Some(controls) => controls,
        None => WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("avatars.html".into()))
            .title("Avatar controls · VRC Together")
            .inner_size(1120., 740.)
            .min_inner_size(640., 500.)
            .resizable(true)
            .focused(false)
            .disable_drag_drop_handler()
            .visible(false)
            .build()
            .map_err(|_| CLOSED)?,
    };
    if !state.0.lock().map_err(|_| CLOSED)?.enabled {
        let _ = controls.destroy();
        return Err(DISABLED);
    }
    controls.unminimize().map_err(|_| CLOSED)?;
    controls.show().map_err(|_| CLOSED)?;
    if focus {
        controls.set_focus().map_err(|_| CLOSED)?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn avatar_controls(
    window: WebviewWindow,
    controls: State<'_, Controls>,
    epoch: u32,
    command: Command,
) -> Result<Context, String> {
    if window.label() != WINDOW || !window.url().is_ok_and(|url| allowed(WINDOW, &url)) {
        return Err(CLOSED.into());
    }
    let app = window.app_handle();
    let mut inner = controls.0.lock().map_err(|_| CLOSED)?;
    if !inner.enabled {
        return Err(DISABLED.into());
    }
    if epoch != inner.epoch && !matches!(command, Command::Snapshot | Command::Stop) {
        return Err("The session changed. Try again.".into());
    }
    match command {
        Command::Snapshot | Command::Stop => inner.stop(),
        Command::Status => {}
        Command::Host => inner.start(app.clone(), Start::Host)?,
        Command::Join { code, remember } => {
            inner.start(app.clone(), Start::Join(Zeroizing::new(code), remember))?
        }
        Command::Resume | Command::Edit => {
            let link = inner.store.link()?.ok_or(CLOSED)?;
            let mode = if matches!(command, Command::Edit) {
                Start::Edit(link)
            } else {
                Start::Resume(link)
            };
            inner.start(app.clone(), mode)?;
        }
        Command::Forget => {
            inner.stop();
            inner.store.forget()?;
        }
        Command::SignIn => {
            let context = inner.context();
            drop(inner);
            platform::show(app, true);
            app.emit_to(EventTarget::webview_window("main"), "avatar-sign-in", ())
                .map_err(|_| CLOSED)?;
            return Ok(context);
        }
        Command::Send { action } => {
            inner
                .worker
                .as_ref()
                .ok_or(CLOSED)?
                .commands
                .try_send(action)
                .map_err(|_| "Wait for the current change.")?;
        }
    }
    Ok(inner.context())
}
