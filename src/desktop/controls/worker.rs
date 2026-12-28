use super::{
    CLOSED, CachedState, Controls, DRAFT_ID, Envelope, Inner, MAX_LIVE_LINKS, RECONNECT_BACKOFF,
    RELAY, Start, WINDOW, Worker, guest, owner,
    protocol::{Event, Interface, Revocation},
    remember::WRONG_USER,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, EventTarget};
use tokio::{sync::mpsc, time::sleep};
use vrctogether::osc;

impl Inner {
    pub(super) fn start(
        &mut self,
        controls: Controls,
        app: AppHandle,
        session_id: String,
        mode: Start,
    ) -> Result<(), String> {
        self.prune_finished();
        if self.workers.contains_key(&session_id) {
            return Err("End this session first.".into());
        }
        if self.workers.len() >= MAX_LIVE_LINKS {
            return Err("Pause another friend connection first.".into());
        }
        let endpoint = self.endpoint;
        let (owner, editing, label, link_id) = match &mode {
            Start::Edit(link) => {
                link.check(self.user.as_ref())?;
                if !link.is_owner() {
                    return Err(CLOSED.into());
                }
                (true, true, link.label.clone(), Some(link.id.clone()))
            }
            Start::Resume(link) => {
                link.check(self.user.as_ref())?;
                (
                    link.is_owner(),
                    false,
                    link.label.clone(),
                    Some(link.id.clone()),
                )
            }
            Start::Host { label } => (true, false, label.clone(), None),
            Start::Join { label, .. } => (false, false, label.clone(), None),
        };
        if owner && endpoint.is_none() {
            return Err(osc::NO_OSC.into());
        }
        self.epoch = self.epoch.wrapping_add(1);
        let epoch = self.epoch;
        let account = self
            .account
            .as_ref()
            .filter(|_| owner)
            .map(|(api, user)| (api.clone(), user.id.clone()));
        let (commands, actions) = mpsc::channel(48);
        let (events, mut output) = mpsc::channel(96);
        let permission = Revocation::default();
        let agent = self.agent.clone();
        let sharing = Arc::new(AtomicBool::new(false));
        let active = Arc::clone(&sharing);
        let cached = Arc::new(Mutex::new(CachedState::default()));
        let cached_writer = Arc::clone(&cached);
        let mut ui = Interface {
            link_id,
            label,
            store: self.store.clone(),
            log_dir: self.log_dir.clone(),
            user: self.user.clone(),
            companion: self.companion.clone(),
            actions,
            events,
            permission: permission.clone(),
        };
        let mut emit_id = session_id.clone();
        let controls_ref = controls;
        let task = tokio::spawn(async move {
            let run_task = async move {
                match mode {
                    Start::Join {
                        code,
                        remember,
                        label,
                    } => guest::run(RELAY, code, remember, label, &mut ui).await,
                    Start::Host { .. } => {
                        owner::run(RELAY, endpoint.ok_or(osc::NO_OSC)?, account, &mut ui).await
                    }
                    Start::Edit(link) => {
                        owner::edit(endpoint.ok_or(osc::NO_OSC)?, account, link, &mut ui).await
                    }
                    Start::Resume(link) => {
                        let mut attempt = 0usize;
                        loop {
                            let started_at = tokio::time::Instant::now();
                            let latest = ui
                                .store
                                .get(&link.id)
                                .ok()
                                .flatten()
                                .unwrap_or_else(|| Arc::clone(&link));
                            let res = if owner {
                                owner::resume(
                                    RELAY,
                                    endpoint.ok_or(osc::NO_OSC)?,
                                    account.clone(),
                                    agent.clone(),
                                    latest,
                                    &mut ui,
                                )
                                .await
                            } else {
                                guest::resume(RELAY, latest.secret, &mut ui).await
                            };
                            match res {
                                Ok(()) => return Ok(()),
                                Err(err) if err == WRONG_USER || err == osc::NO_OSC => {
                                    return Err(err);
                                }
                                Err(_) => {
                                    if started_at.elapsed() >= Duration::from_secs(30) {
                                        attempt = 0;
                                    }
                                    let wait =
                                        RECONNECT_BACKOFF[attempt.min(RECONNECT_BACKOFF.len() - 1)];
                                    attempt = attempt.saturating_add(1);
                                    sleep(Duration::from_secs(wait)).await;
                                    if ui
                                        .store
                                        .get(&link.id)
                                        .ok()
                                        .flatten()
                                        .is_none_or(|l| l.paused)
                                    {
                                        return Ok(());
                                    }
                                }
                            }
                        }
                    }
                }
            };
            tokio::pin!(run_task);
            loop {
                let event = tokio::select! {
                    result = &mut run_task => Event::End {
                        message: result.err().unwrap_or_default(),
                    },
                    Some(event) = output.recv() => event,
                };
                if let Event::Remembered { id } = &event {
                    if emit_id == DRAFT_ID
                        && let Ok(mut inner) = controls_ref.0.lock()
                    {
                        if let Some(worker) = inner.workers.remove(DRAFT_ID) {
                            inner.workers.insert(id.clone(), worker);
                        }
                        if inner.active_id.as_deref() == Some(DRAFT_ID) {
                            inner.active_id = Some(id.clone());
                        }
                    }
                    emit_id = id.clone();
                }
                if matches!(
                    event,
                    Event::Control { .. } | Event::Choose { live: true, .. }
                ) {
                    active.store(true, Ordering::Relaxed);
                } else if matches!(event, Event::End { .. }) {
                    active.store(false, Ordering::Relaxed);
                }
                if let Ok(mut guard) = cached_writer.lock() {
                    guard.apply(&event);
                }
                let _ = app.emit_to(
                    EventTarget::webview_window(WINDOW),
                    "avatar-event",
                    Envelope {
                        epoch,
                        session_id: &emit_id,
                        event: &event,
                    },
                );
                if matches!(
                    event,
                    Event::Remembered { .. }
                        | Event::Control { .. }
                        | Event::Choose { live: true, .. }
                        | Event::End { .. }
                ) && let Ok(mut inner) = controls_ref.0.lock()
                {
                    if matches!(event, Event::End { .. })
                        && inner
                            .workers
                            .get(&emit_id)
                            .is_some_and(|worker| Arc::ptr_eq(&worker.sharing, &active))
                    {
                        inner.workers.remove(&emit_id);
                    }
                    let _ = app.emit_to(
                        EventTarget::webview_window(WINDOW),
                        "avatar-context",
                        inner.context(),
                    );
                }
                if matches!(event, Event::End { .. }) {
                    return;
                }
            }
        });
        self.workers.insert(
            session_id,
            Worker {
                sharing,
                owner,
                editing,
                permission,
                commands,
                cached,
                task,
            },
        );
        Ok(())
    }
}
