use super::{
    CLOSED, Context, Controls, DISABLED, DRAFT_ID, Start, WINDOW, account,
    protocol::{Action, OscAccess, PublicAccess},
    remember::AccessPatch,
};
use serde::Deserialize;
use tauri::{Manager, State, WebviewWindow};
use zeroize::Zeroizing;

const SIGN_IN_REQUIRED: &str = "Sign in to VRChat first.";

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Command {
    Snapshot {
        #[serde(default)]
        id: Option<String>,
    },
    Status,
    Select {
        id: String,
    },
    Host {
        #[serde(default)]
        label: String,
    },
    Join {
        code: String,
        remember: bool,
        #[serde(default)]
        label: String,
    },
    Resume {
        #[serde(default)]
        id: Option<String>,
    },
    Edit {
        #[serde(default)]
        id: Option<String>,
    },
    Pause {
        #[serde(default)]
        id: Option<String>,
    },
    UpdateLink {
        id: String,
        #[serde(default)]
        label: Option<String>,
        #[serde(default, rename = "syncHome")]
        sync_home: Option<bool>,
        #[serde(default, rename = "followFriend")]
        follow_friend: Option<bool>,
    },
    UpdateAccess {
        id: String,
        #[serde(default, rename = "allToggles")]
        all_toggles: Option<bool>,
        #[serde(default)]
        owned: Option<bool>,
        #[serde(default)]
        public: Option<PublicAccess>,
        #[serde(default)]
        osc: Option<OscAccess>,
    },
    Forget {
        #[serde(default)]
        id: Option<String>,
    },
    Send {
        #[serde(default)]
        id: Option<String>,
        action: Action,
    },
    Stop {
        #[serde(default)]
        id: Option<String>,
    },
}

pub(in super::super) fn allowed(label: &str, url: &url::Url) -> bool {
    account::allowed_main_url(url)
        && url.query().is_none()
        && url.fragment().is_none()
        && label == WINDOW
        && matches!(url.path(), "/" | "/index.html")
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
    let controls_ref = controls.inner().clone();
    let mut inner = controls.0.lock().map_err(|_| CLOSED)?;
    if !inner.enabled {
        return Err(DISABLED.into());
    }
    if !inner.authenticated && !matches!(command, Command::Snapshot { .. } | Command::Status) {
        return Err(SIGN_IN_REQUIRED.into());
    }
    inner.prune_finished();
    let ignore_epoch = matches!(
        command,
        Command::Snapshot { .. }
            | Command::Status
            | Command::Select { .. }
            | Command::Stop { .. }
            | Command::Pause { .. }
            | Command::Resume { .. }
            | Command::UpdateLink { .. }
            | Command::UpdateAccess { .. }
            | Command::Forget { .. }
    );
    if epoch != inner.epoch && !ignore_epoch {
        return Err("The session changed. Try again.".into());
    }
    match command {
        Command::Snapshot { id } => {
            if let Some(id) = id {
                inner.active_id = Some(id);
            }
        }
        Command::Status => {}
        Command::Select { id } => {
            inner.active_id = Some(id);
        }
        Command::Host { label } => {
            inner.stop_id(DRAFT_ID);
            inner.active_id = Some(DRAFT_ID.into());
            inner.start(
                controls_ref,
                app.clone(),
                DRAFT_ID.into(),
                Start::Host { label },
            )?;
        }
        Command::Join {
            code,
            remember,
            label,
        } => {
            inner.stop_id(DRAFT_ID);
            inner.active_id = Some(DRAFT_ID.into());
            inner.start(
                controls_ref,
                app.clone(),
                DRAFT_ID.into(),
                Start::Join {
                    code: Zeroizing::new(code),
                    remember,
                    label,
                },
            )?;
        }
        Command::Resume { id } => {
            let link = match id.as_deref() {
                Some(id) => inner.store.get(id)?,
                None => inner.store.link()?,
            }
            .ok_or(CLOSED)?;
            let link = inner
                .store
                .update_meta(&link.id, None, None, None, Some(false))?;
            inner.stop_id(&link.id);
            inner.active_id = Some(link.id.clone());
            inner.start(
                controls_ref,
                app.clone(),
                link.id.clone(),
                Start::Resume(link),
            )?;
        }
        Command::Edit { id } => {
            let link = match id.as_deref() {
                Some(id) => inner.store.get(id)?,
                None => inner.store.link()?,
            }
            .ok_or(CLOSED)?;
            inner.stop_id(&link.id);
            inner.active_id = Some(link.id.clone());
            inner.start(
                controls_ref,
                app.clone(),
                link.id.clone(),
                Start::Edit(link),
            )?;
        }
        Command::Pause { id } => {
            let target = id
                .or_else(|| inner.active_id.clone())
                .unwrap_or_else(|| DRAFT_ID.into());
            if target != DRAFT_ID {
                let _ = inner
                    .store
                    .update_meta(&target, None, None, None, Some(true));
            }
            inner.stop_id(&target);
        }
        Command::UpdateLink {
            id,
            label,
            sync_home,
            follow_friend,
        } => {
            inner
                .store
                .update_meta(&id, label.as_deref(), sync_home, follow_friend, None)?;
        }
        Command::UpdateAccess {
            id,
            all_toggles,
            owned,
            public,
            osc,
        } => {
            let user = inner.user.clone().or_else(|| inner.auth_user.clone());
            let updated = inner.store.update_access(
                &id,
                user.as_ref(),
                AccessPatch {
                    all_toggles,
                    owned,
                    public,
                    osc,
                },
            )?;
            let restart = inner
                .workers
                .get(&id)
                .is_some_and(|w| w.owner && !w.editing && !w.task.is_finished());
            if restart {
                inner.stop_id(&id);
                let _ = inner.start(
                    controls_ref,
                    app.clone(),
                    updated.id.clone(),
                    Start::Resume(updated),
                );
            }
        }
        Command::Forget { id } => match id {
            Some(target) => {
                inner.stop_id(&target);
                inner.store.forget_one(&target)?;
                if inner.active_id.as_deref() == Some(target.as_str()) {
                    inner.active_id = None;
                }
            }
            None => {
                inner.stop_all();
                inner.store.forget_all()?;
                inner.active_id = None;
            }
        },
        Command::Stop { id } => match id {
            Some(target) => inner.stop_id(&target),
            None => inner.stop_all(),
        },
        Command::Send { id, action } => {
            let target = id
                .or_else(|| inner.active_id.clone())
                .unwrap_or_else(|| DRAFT_ID.into());
            inner
                .workers
                .get(&target)
                .ok_or(CLOSED)?
                .commands
                .try_send(action)
                .map_err(|_| "Wait for the current change.")?;
        }
    }
    Ok(inner.context())
}
