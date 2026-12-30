mod catalog;
pub(super) mod dispatch;
mod guest;
mod looks;
mod menu;
mod owner;
mod previews;
mod protocol;
mod public;
mod remember;
mod state;
mod transport;
mod wire;
mod worker;

pub(super) use dispatch::allowed;
pub(crate) use protocol::CompanionSignal;
pub(crate) use state::CachedState;

use super::{Controller, account};
use protocol::{Action, Event, Revocation};
use remember::{Link, Store};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use tauri::{AppHandle, Emitter, EventTarget};
use tokio::{sync::mpsc, task::JoinHandle};
use vrctogether::{
    api::{Account, Api},
    config::Home,
    links::UserId,
    osc::Endpoint,
    session::Room,
};
use zeroize::Zeroizing;

const RELAY: &str = "wss://whyknot.dev/api/vrctogether/ws";
const WINDOW: &str = "main";
const DRAFT_ID: &str = "draft";
const MAX_LIVE_LINKS: usize = 4;
const CLOSED: &str = "Reopen VRC Together to continue.";
const DISABLED: &str = "Turn on Avatar controls in Settings first.";
const RECONNECT_BACKOFF: [u64; 4] = [2, 5, 15, 30];

#[derive(Clone)]
pub(super) struct Controls(Arc<Mutex<Inner>>);

struct Inner {
    enabled: bool,
    authenticated: bool,
    auth_user: Option<UserId>,
    store: Store,
    log_dir: PathBuf,
    companion: mpsc::Sender<CompanionSignal>,
    user: Option<UserId>,
    agent: Option<String>,
    epoch: u32,
    seq: AtomicU64,
    endpoint: Option<Endpoint>,
    account: Option<(Api, Account)>,
    game: Option<super::platform::Game>,
    launch: u32,
    active_id: Option<String>,
    workers: BTreeMap<String, Worker>,
}

enum Start {
    Host {
        label: String,
    },
    Edit(Arc<Link>),
    Join {
        code: Zeroizing<String>,
        remember: bool,
        label: String,
    },
    Resume(Arc<Link>),
}

struct Worker {
    sharing: Arc<AtomicBool>,
    owner: bool,
    editing: bool,
    permission: Revocation,
    commands: mpsc::Sender<Action>,
    cached: Arc<Mutex<CachedState>>,
    task: JoinHandle<()>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.permission.stop();
        self.task.abort();
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccessSummary {
    toggles: usize,
    all_toggles: bool,
    avatars: usize,
    owned: bool,
    public: protocol::PublicAccess,
    osc: protocol::OscAccess,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedLinkView {
    pub id: String,
    pub label: String,
    pub owner: bool,
    pub ready: bool,
    pub paused: bool,
    pub live: bool,
    pub connecting: bool,
    pub editing: bool,
    pub sync_home: bool,
    pub follow_friend: bool,
    pub access: Option<AccessSummary>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Context {
    pub epoch: u32,
    pub seq: u64,
    pub running: bool,
    pub seconds: u64,
    pub launch: u32,
    pub available: bool,
    pub verified: bool,
    pub account: Option<String>,
    pub active_id: Option<String>,
    pub links: Vec<SavedLinkView>,
    pub store_error: Option<String>,
    pub saved: Option<&'static str>,
    pub ready: bool,
    pub access: Option<AccessSummary>,
    pub cached: Option<CachedState>,
    pub draft_active: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Envelope<'event> {
    epoch: u32,
    session_id: &'event str,
    #[serde(flatten)]
    event: &'event Event,
}

fn summarize(link: &Link) -> Option<AccessSummary> {
    link.access.as_ref().map(|access| AccessSummary {
        toggles: access.toggle_count(),
        all_toggles: access.all_toggles,
        avatars: access.avatars.len(),
        owned: access.allows_owned(),
        public: access.public,
        osc: access.osc,
    })
}

impl Inner {
    fn prune_finished(&mut self) {
        self.workers.retain(|_, worker| !worker.task.is_finished());
    }

    fn resolve_active_id(&self, saved_links: &[Arc<Link>]) -> Option<String> {
        if let Some(id) = &self.active_id
            && ((id == DRAFT_ID && self.workers.contains_key(DRAFT_ID))
                || saved_links.iter().any(|l| l.id == *id))
        {
            return Some(id.clone());
        }
        if self.workers.contains_key(DRAFT_ID) {
            return Some(DRAFT_ID.into());
        }
        saved_links.first().map(|l| l.id.clone())
    }

    fn context(&self) -> Context {
        let (links_vec, store_error) = match self.store.links() {
            Ok(list) => (list, None),
            Err(err) => (Vec::new(), Some(err)),
        };
        let active_id = self.resolve_active_id(&links_vec);
        let views: Vec<SavedLinkView> = links_vec
            .iter()
            .map(|link| {
                let owner = link.is_owner();
                let ready = if owner {
                    self.endpoint.is_some() && link.check(self.user.as_ref()).is_ok()
                } else {
                    true
                };
                let worker = self.workers.get(&link.id).filter(|w| !w.task.is_finished());
                let live = worker.is_some_and(|w| w.sharing.load(Ordering::Relaxed));
                let editing = worker.is_some_and(|w| w.editing);
                let connecting = worker.is_some() && !live && !editing;
                SavedLinkView {
                    id: link.id.clone(),
                    label: link.label.clone(),
                    owner,
                    ready,
                    paused: link.paused,
                    live,
                    connecting,
                    editing,
                    sync_home: link.sync_home,
                    follow_friend: link.follow_friend,
                    access: summarize(link),
                }
            })
            .collect();
        let focused = active_id
            .as_deref()
            .and_then(|id| views.iter().find(|v| v.id == id))
            .or_else(|| views.first());
        let (saved, ready, access) = if store_error.is_some() {
            (Some("invalid"), false, None)
        } else if let Some(first) = focused {
            (
                Some(if first.owner { "owner" } else { "guest" }),
                first.ready,
                first.access.clone(),
            )
        } else {
            (None, false, None)
        };
        let cached = active_id.as_deref().and_then(|id| {
            self.workers
                .get(id)
                .filter(|w| !w.task.is_finished())
                .and_then(|w| w.cached.lock().ok().map(|c| c.clone()))
        });
        let draft_active = self
            .workers
            .get(DRAFT_ID)
            .is_some_and(|w| !w.task.is_finished());
        Context {
            epoch: self.epoch,
            seq: self.seq.fetch_add(1, Ordering::Relaxed) + 1,
            running: self.game.is_some(),
            seconds: protocol::DURATION.as_secs(),
            launch: self.launch,
            available: self.endpoint.is_some(),
            verified: self.user.is_some(),
            account: self.account.as_ref().map(|(_, a)| a.display_name.clone()),
            active_id,
            links: views,
            store_error,
            saved,
            ready,
            access,
            cached,
            draft_active,
        }
    }

    fn stop_all(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.workers.clear();
    }

    fn stop_id(&mut self, id: &str) {
        if self.workers.remove(id).is_some() {
            self.epoch = self.epoch.wrapping_add(1);
        }
    }
}

impl Controls {
    pub(super) fn new(
        dir: &Path,
        log_dir: PathBuf,
        agent: Option<String>,
        companion: mpsc::Sender<CompanionSignal>,
    ) -> Self {
        Self(Arc::new(Mutex::new(Inner {
            enabled: true,
            authenticated: false,
            auth_user: None,
            store: Store::open(dir),
            log_dir,
            companion,
            user: None,
            agent,
            epoch: 0,
            seq: AtomicU64::new(0),
            endpoint: None,
            account: None,
            game: None,
            launch: 0,
            active_id: None,
            workers: BTreeMap::new(),
        })))
    }

    pub(super) fn enable(&self, app: &AppHandle, enabled: bool) {
        let Ok(mut inner) = self.0.lock() else {
            return;
        };
        if enabled == inner.enabled {
            return;
        }
        inner.enabled = enabled;
        if !enabled {
            inner.stop_all();
            inner.account = None;
            inner.user = None;
            inner.endpoint = None;
            let context = inner.context();
            drop(inner);
            let _ = app.emit_to(
                EventTarget::webview_window(WINDOW),
                "avatar-context",
                context,
            );
        }
    }

    pub(super) fn active(&self) -> bool {
        self.0.lock().is_ok_and(|state| {
            state
                .workers
                .values()
                .any(|worker| worker.sharing.load(Ordering::Relaxed) && !worker.task.is_finished())
        })
    }

    pub(super) fn has_guest_session(&self) -> bool {
        self.0.lock().is_ok_and(|state| {
            state.workers.values().any(|worker| {
                !worker.owner
                    && worker.sharing.load(Ordering::Relaxed)
                    && !worker.task.is_finished()
            })
        })
    }

    pub(super) fn stop_closing(&self) {
        if let Ok(mut inner) = self.0.lock() {
            inner.stop_all();
        }
    }

    pub(super) fn pause_all(&self, app: &AppHandle) {
        if let Ok(mut inner) = self.0.lock() {
            if let Ok(links) = inner.store.links() {
                for link in links {
                    let _ = inner
                        .store
                        .update_meta(&link.id, None, None, None, Some(true));
                }
            }
            inner.stop_all();
            let context = inner.context();
            drop(inner);
            let _ = app.emit_to(
                EventTarget::webview_window(WINDOW),
                "avatar-context",
                context,
            );
        }
    }

    pub(super) fn broadcast_home(&self, home: &Home, only_id: Option<&str>) -> usize {
        let Ok(inner) = self.0.lock() else {
            return 0;
        };
        let Ok(links) = inner.store.links() else {
            return 0;
        };
        let mut sent = 0;
        for link in links {
            if !link.sync_home || only_id.is_some_and(|id| id != link.id) {
                continue;
            }
            if let Some(worker) = inner
                .workers
                .get(&link.id)
                .filter(|w| !w.task.is_finished() && w.sharing.load(Ordering::Relaxed))
                && worker
                    .commands
                    .try_send(Action::PushHome {
                        link: home.link.clone(),
                        name: home.name.clone(),
                    })
                    .is_ok()
            {
                sent += 1;
            }
        }
        sent
    }

    pub(super) fn broadcast_room(&self, room: &Room) {
        if room.solo_home {
            return;
        }
        let Ok(inner) = self.0.lock() else {
            return;
        };
        let Ok(links) = inner.store.links() else {
            return;
        };
        for link in links {
            if !link.follow_friend {
                continue;
            }
            if let Some(worker) = inner
                .workers
                .get(&link.id)
                .filter(|w| !w.task.is_finished() && w.sharing.load(Ordering::Relaxed))
            {
                let _ = worker.commands.try_send(Action::PushRoom {
                    link: room.link.clone(),
                    name: room.name.clone(),
                });
            }
        }
    }
}

impl Controller {
    pub(super) fn sync_controls(&self) {
        if !self.cfg.avatars_enabled || self.config_error.is_some() {
            self.controls.enable(&self.app, false);
            return;
        }
        self.controls.enable(&self.app, true);
        let Ok(mut inner) = self.controls.0.lock() else {
            return;
        };
        inner.prune_finished();
        let authenticated = self.auth.account.is_some();
        let auth_user = self.auth.account.as_ref().map(|(_, a)| a.id.clone());
        let login_changed = authenticated != inner.authenticated || auth_user != inner.auth_user;
        inner.authenticated = authenticated;
        inner.auth_user = auth_user;
        if !authenticated {
            let had_workers = !inner.workers.is_empty();
            inner.stop_all();
            inner.account = None;
            if login_changed || had_workers {
                let context = inner.context();
                drop(inner);
                let _ = self.app.emit_to(
                    EventTarget::webview_window(WINDOW),
                    "avatar-context",
                    context,
                );
            }
            return;
        }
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
        let mut changed = login_changed || device_changed || auth_changed || name_changed;

        if device_changed || auth_changed {
            let to_stop: Vec<String> = inner
                .workers
                .iter()
                .filter(|(_, w)| w.owner)
                .map(|(k, _)| k.clone())
                .collect();
            for key in to_stop {
                inner.stop_id(&key);
                changed = true;
            }
        }
        if new_game && self.game.is_some() {
            inner.launch = inner.launch.wrapping_add(1);
        }
        inner.user = user.cloned();
        inner.account = signed_in.cloned();
        inner.game = self.game;
        inner.endpoint = endpoint;

        if let Ok(saved_links) = inner.store.links() {
            for link in saved_links {
                if link.paused
                    || inner.workers.contains_key(&link.id)
                    || inner.workers.len() >= MAX_LIVE_LINKS
                {
                    continue;
                }
                let ready = if link.is_owner() {
                    inner.endpoint.is_some() && link.check(inner.user.as_ref()).is_ok()
                } else {
                    true
                };
                if ready
                    && inner
                        .start(
                            self.controls.clone(),
                            self.app.clone(),
                            link.id.clone(),
                            Start::Resume(link),
                        )
                        .is_ok()
                {
                    changed = true;
                }
            }
        }
        if !changed {
            return;
        }
        let context = inner.context();
        drop(inner);
        let _ = self.app.emit_to(
            EventTarget::webview_window(WINDOW),
            "avatar-context",
            context,
        );
    }
}
