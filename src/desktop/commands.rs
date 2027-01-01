use super::{Controller, Exit, platform, steam, view::View};
use serde::Deserialize;
use std::time::Duration;
use tauri::{Manager, State, WebviewWindow};
use tauri_plugin_autostart::ManagerExt;
use tokio::sync::{mpsc, oneshot};
use vrctogether::{
    api::TwoFactorMethod,
    config::Settings,
    links::{Launch, UserId},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Flag {
    PartyEnabled,
    HomeEnabled,
    AvatarsEnabled,
    AutoInvite,
    OpenInvites,
    AutoAcceptRequests,
    RedirectHome,
    ShowOnLaunch,
    AutoUpdates,
    StartWithWindows,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Command {
    Snapshot,
    Repair,
    AddFriend {
        profile: String,
        name: String,
    },
    EditFriend {
        current: UserId,
        profile: String,
        name: String,
    },
    ToggleFriend {
        id: UserId,
        active: bool,
    },
    RemoveFriend {
        id: UserId,
    },
    LoadFriends {
        #[serde(default)]
        refresh: bool,
    },
    Home {
        link: String,
        name: String,
    },
    AddHome {
        link: String,
        name: String,
        #[serde(default)]
        activate: bool,
    },
    EditHome {
        current: Launch,
        link: String,
        name: String,
    },
    SelectHome {
        link: Launch,
    },
    RemoveSavedHome {
        link: Launch,
    },
    RemoveHome,
    OpenInstance {
        link: Launch,
    },
    RequestInvite {
        id: UserId,
    },
    DismissQueue,
    SyncHome {
        #[serde(default, rename = "linkId")]
        link_id: Option<String>,
    },
    Import {
        text: String,
    },
    Switch {
        flag: Flag,
        enabled: Option<bool>,
    },
    Invite {
        #[serde(default)]
        id: Option<UserId>,
    },
    CancelInvite,
    OpenHome,
    SignIn {
        username: String,
        password: String,
    },
    VerifyTwoFactor {
        method: TwoFactorMethod,
        code: String,
    },
    SignInQr,
    OpenSignIn,
    CancelSignIn,
    SignOut,
    CheckUpdate,
    InstallUpdate,
    QueueSteam,
    ClearSteamHome,
    SetLaunchWithGame {
        enabled: bool,
    },
    CancelSteam,
    OpenSupport,
    Quit,
}

pub enum Internal {
    WindowClose,
    AttachGameSession,
}

pub enum Inbox {
    Request(Request),
    Internal(Internal),
}

pub struct Request {
    pub action: Command,
    pub reply: Option<oneshot::Sender<Result<View, String>>>,
}

pub type Sender = mpsc::Sender<Inbox>;

#[tauri::command]
pub async fn dispatch(
    window: WebviewWindow,
    tx: State<'_, Sender>,
    action: Command,
) -> Result<View, String> {
    if window.label() != "main"
        || !window
            .url()
            .is_ok_and(|u| super::controls::allowed("main", &u))
    {
        return Err("Open the desktop app to continue.".into());
    }
    let (reply, result) = oneshot::channel();
    tx.try_send(Inbox::Request(Request {
        action,
        reply: Some(reply),
    }))
    .map_err(|_| "The app is busy. Try again.")?;
    tokio::time::timeout(Duration::from_secs(10), result)
        .await
        .map_err(|_| "The app didn’t respond. Try again.")?
        .map_err(|_| "The app has closed.")?
}

impl Controller {
    pub fn act(&mut self, cmd: Command) -> Result<(), &'static str> {
        let allowed_signed_out = matches!(
            &cmd,
            Command::Snapshot
                | Command::Repair
                | Command::SignIn { .. }
                | Command::VerifyTwoFactor { .. }
                | Command::SignInQr
                | Command::OpenSignIn
                | Command::CancelSignIn
                | Command::SignOut
                | Command::CheckUpdate
                | Command::InstallUpdate
                | Command::OpenSupport
                | Command::Quit
        );
        if !allowed_signed_out && self.auth.account.is_none() {
            return Err("Sign in to VRChat first.");
        }
        match &cmd {
            Command::AddFriend { .. }
            | Command::EditFriend { .. }
            | Command::ToggleFriend { .. }
            | Command::RemoveFriend { .. }
            | Command::LoadFriends { .. }
            | Command::Invite { .. }
            | Command::RequestInvite { .. }
            | Command::Switch {
                flag: Flag::AutoInvite | Flag::OpenInvites | Flag::AutoAcceptRequests,
                ..
            } if !self.cfg.party_enabled => return Err("Turn on Party in Settings first."),
            Command::Home { .. }
            | Command::AddHome { .. }
            | Command::EditHome { .. }
            | Command::SelectHome { .. }
            | Command::RemoveSavedHome { .. }
            | Command::RemoveHome
            | Command::OpenHome
            | Command::QueueSteam
            | Command::Switch {
                flag: Flag::RedirectHome,
                ..
            } if !self.cfg.home_enabled => return Err("Turn on Shared home in Settings first."),
            _ => {}
        }
        let mut next = self.cfg.clone();
        match cmd {
            Command::Snapshot => return Ok(()),
            Command::Repair => return self.repair(),
            Command::AddFriend { profile, name } => next.add_friend(&profile, &name)?,
            Command::EditFriend {
                current,
                profile,
                name,
            } => next.update_friend(&current, &profile, &name)?,
            Command::ToggleFriend { id, active } => next.set_friend_active(&id, active)?,
            Command::RemoveFriend { id } => next.remove_friend(&id)?,
            Command::LoadFriends { refresh } => return self.load_directory(refresh),
            Command::Home { link, name } => {
                let first = self.cfg.home.is_none();
                next.set_home(&link, &name)?;
                if first {
                    next.redirect_home = true;
                }
                if let Some(home) = &next.home {
                    self.controls.broadcast_home(home, None);
                }
            }
            Command::AddHome {
                link,
                name,
                activate,
            } => {
                let first = self.cfg.home.is_none();
                next.add_home(&link, &name, activate)?;
                if first {
                    next.redirect_home = true;
                }
                if activate && let Some(home) = &next.home {
                    self.controls.broadcast_home(home, None);
                }
            }
            Command::EditHome {
                current,
                link,
                name,
            } => {
                next.edit_home(&current, &link, &name)?;
            }
            Command::SelectHome { link } => {
                next.select_home(&link)?;
                if let Some(home) = &next.home {
                    self.controls.broadcast_home(home, None);
                }
            }
            Command::RemoveSavedHome { link } => {
                next.remove_saved_home(&link)?;
            }
            Command::RemoveHome => {
                next.remove_home();
            }
            Command::OpenInstance { link } => {
                return self.open(link, super::travel::Reason::Join);
            }
            Command::RequestInvite { id } => {
                return self.request_invite(id);
            }
            Command::DismissQueue => {
                self.pulse.queue_ready = None;
                return Ok(());
            }
            Command::SyncHome { link_id } => {
                let home = self
                    .cfg
                    .home
                    .as_ref()
                    .ok_or("Choose a home instance first.")?;
                let count = self.controls.broadcast_home(home, link_id.as_deref());
                if count == 0 {
                    return Err("Turn on Sync home for a connected friend first.");
                }
                self.note(
                    if count == 1 {
                        "Synced shared home."
                    } else {
                        "Synced shared home to connected friends."
                    },
                    false,
                );
                return Ok(());
            }
            Command::Import { text } => {
                next = next.import(&text)?;
            }
            Command::Switch { flag, enabled } => return self.switch(next, flag, enabled),
            Command::Invite { id } => return self.invite(false, id),
            Command::CancelInvite => {
                self.cancel_invite();
                return Ok(());
            }
            Command::OpenHome => {
                let link = self.home_link()?;
                return self.open(link, super::travel::Reason::Manual);
            }
            Command::SignIn { username, password } => {
                return self.auth.start_password(username, password);
            }
            Command::VerifyTwoFactor { method, code } => {
                return self.auth.verify_two_factor(method, code);
            }
            Command::SignInQr => return self.auth.start_qr(),
            Command::OpenSignIn => return self.auth.open_browser(),
            Command::CancelSignIn => {
                if !self.auth.signing_out {
                    self.auth.cancel();
                }
                return Ok(());
            }
            Command::SignOut => {
                self.session.auto_invite = false;
                self.inviting.cancel();
                self.wave = None;
                self.invite_states.clear();
                self.clear_directory();
                self.feedback = None;
                self.auth.sign_out();
                return Ok(());
            }
            Command::CheckUpdate => return self.updates.check(&self.app),
            Command::InstallUpdate => {
                self.require_idle()?;
                if !self.updates.staged() {
                    return Err("Check for updates first.");
                }
                self.exit = Some(Exit::Update);
                return Ok(());
            }
            Command::QueueSteam => {
                if self.steam.busy() {
                    return Err("Wait for Steam to finish updating.");
                }
                self.home_link()?;
                next.pending_steam_user = Some(steam::active_user()?);
                next.pending_steam_home = true;
                next.pending_steam_clear_home = false;
            }
            Command::ClearSteamHome => {
                if self.steam.busy() {
                    return Err("Wait for Steam to finish updating.");
                }
                let user = steam::active_user()?;
                return self.queue_clear_steam_home(next, user);
            }
            Command::SetLaunchWithGame { enabled } => {
                if self.steam.busy() {
                    return Err("Wait for Steam to finish updating.");
                }
                if enabled {
                    let _ = steam::current_exe()?;
                }
                let user = steam::active_user()?;
                return self.queue_launch_with_game(next, user, enabled);
            }
            Command::CancelSteam => {
                if self.steam.busy() {
                    return Err("Wait for Steam to finish updating.");
                }
                next.clear_pending_steam();
            }
            Command::OpenSupport => {
                return platform::open_support().map_err(|_| "Couldn’t open your browser.");
            }
            Command::Quit => {
                self.exit = Some(Exit::Quit);
                return Ok(());
            }
        }
        self.save(next)
    }

    pub(super) fn queue_clear_steam_home(
        &mut self,
        mut next: Settings,
        user: u32,
    ) -> Result<(), &'static str> {
        if self.steam.busy() {
            return Err("Wait for Steam to finish updating.");
        }
        next.pending_steam_user = Some(user);
        next.pending_steam_home = false;
        next.pending_steam_clear_home = true;
        self.save(next)
    }

    pub(super) fn queue_launch_with_game(
        &mut self,
        mut next: Settings,
        user: u32,
        enabled: bool,
    ) -> Result<(), &'static str> {
        if self.steam.busy() {
            return Err("Wait for Steam to finish updating.");
        }
        next.pending_steam_user = Some(user);
        next.pending_steam_launch = Some(enabled);
        self.save(next)?;
        if enabled && self.startup {
            if self.app.autolaunch().disable().is_ok() {
                self.startup = false;
            }
            self.set_exit_with_game(!self.startup);
        }
        Ok(())
    }

    pub(super) fn load_directory(&mut self, refresh: bool) -> Result<(), &'static str> {
        let Some((api, _)) = self.auth.account.as_ref() else {
            return Err("Sign in to VRChat first.");
        };
        if self.directory_job.busy() {
            return Ok(());
        }
        if !refresh
            && self.directory_loaded
            && self
                .directory_fetched
                .is_some_and(|at| at.elapsed() < Duration::from_secs(30))
        {
            return Ok(());
        }
        self.auth.ready()?;
        self.directory_error = None;
        let api = api.clone();
        self.directory_job
            .start(async move { api.friends_with_presence().await });
        Ok(())
    }

    fn request_invite(&mut self, id: UserId) -> Result<(), &'static str> {
        let Some((api, me)) = self.auth.account.as_ref() else {
            return Err("Sign in to VRChat first.");
        };
        self.auth.ready()?;
        if me.id == id {
            return Err("Choose a friend’s profile instead of your own.");
        }
        if !self.pulse.can_ask(&id) {
            return Err("Wait a moment before asking again.");
        }
        let name = self.friend_label(&id);
        let api = api.clone();
        self.feedback = None;
        self.pulse.request_job.start(async move {
            api.request_invite(&id).await?;
            Ok((id, name))
        });
        Ok(())
    }

    fn switch(
        &mut self,
        mut next: Settings,
        flag: Flag,
        enabled: Option<bool>,
    ) -> Result<(), &'static str> {
        let target = |value: bool| enabled.unwrap_or(!value);
        match flag {
            Flag::PartyEnabled => next.party_enabled = target(next.party_enabled),
            Flag::HomeEnabled => {
                next.home_enabled = target(next.home_enabled);
                if !next.home_enabled {
                    next.clear_pending_steam_home();
                }
            }
            Flag::AvatarsEnabled => next.avatars_enabled = target(next.avatars_enabled),
            Flag::AutoInvite => {
                let value = target(self.session.auto_invite);
                if value && !self.can_auto() {
                    return Err("Sign in, add a friend and start VRChat first.");
                }
                self.session.auto_invite = value;
                if !value && self.wave.as_ref().is_some_and(|w| w.automatic) {
                    self.inviting.cancel();
                    self.wave = None;
                }
                self.feedback = None;
                return Ok(());
            }
            Flag::OpenInvites => next.open_invites = target(next.open_invites),
            Flag::AutoAcceptRequests => {
                next.auto_accept_requests = target(next.auto_accept_requests);
            }
            Flag::RedirectHome => next.redirect_home = target(next.redirect_home),
            Flag::ShowOnLaunch => next.show_on_launch = target(next.show_on_launch),
            Flag::AutoUpdates => next.auto_updates = target(next.auto_updates),
            Flag::StartWithWindows => {
                let item = self.app.autolaunch();
                let value = target(self.startup);
                if value { item.enable() } else { item.disable() }
                    .map_err(|_| "Couldn’t change Windows startup.")?;
                self.startup = value;
                if value {
                    self.set_exit_with_game(false);
                } else if !self.watch_mode {
                    self.set_exit_with_game(true);
                }
                return Ok(());
            }
        }
        self.save(next)
    }

    fn home_link(&self) -> Result<Launch, &'static str> {
        self.cfg
            .home
            .as_ref()
            .map(|h| h.link.clone())
            .ok_or("Choose a home instance first.")
    }

    fn require_idle(&mut self) -> Result<(), &'static str> {
        if self.steam.busy() || self.processes.refresh()?.0.is_some() {
            return Err("Close VRChat and finish Steam changes first.");
        }
        Ok(())
    }

    pub(super) async fn finish_exit(&mut self, exit: Exit) {
        self.controls.stop_closing();
        self.pulse.disconnect();
        self.session.auto_invite = false;
        self.cancel_travel();
        self.clear_directory();
        self.updates.job.cancel();
        if self.steam.busy() {
            let result = self.steam.finish().await;
            self.steam_done(result);
        }
        if self.auth.signing_out {
            if self.auth.job.busy() {
                let result = self.auth.job.finish().await;
                if let Some(warning) = self.auth.complete(result) {
                    self.log("WARN", warning);
                }
            }
        } else if let Some(warning) = self.auth.shutdown() {
            self.log("WARN", warning);
        }
        match exit {
            Exit::Update => {
                if let Err(e) = self
                    .require_idle()
                    .and_then(|()| self.updates.install(true))
                {
                    self.note(e, true);
                }
            }
            Exit::Quit => {
                if self.cfg.auto_updates
                    && self.updates.staged()
                    && self.require_idle().is_ok()
                    && let Err(e) = self.updates.install(false)
                {
                    self.log("WARN", e);
                }
                self.app.exit(0);
            }
        }
    }

    pub fn on_inbox(&mut self, msg: Inbox) {
        match msg {
            Inbox::Request(req) => self.on_request(req),
            Inbox::Internal(Internal::WindowClose) => self.on_window_close(),
            Inbox::Internal(Internal::AttachGameSession) => self.on_attach_game_session(),
        }
    }

    pub fn on_request(&mut self, req: Request) {
        if req.reply.as_ref().is_some_and(|r| r.is_closed()) {
            return;
        }
        let result = self.act(req.action);
        if let Some(reply) = req.reply {
            let _ = reply.send(result.map(|()| self.view()).map_err(String::from));
        } else if let Err(e) = result {
            self.note(e, true);
            if self.app.get_webview_window("main").is_some() {
                platform::show(&self.app, true);
            }
        }
    }
}
