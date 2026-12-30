use super::super::super::job::Job;
use super::{
    Account, Change, Channel, Feedback, Interface, Packet, Publish, Request, Result, Sharing,
    catalog, protocol,
};
use std::{sync::Arc, time::Duration};
use tokio::time::{Instant, sleep_until};
use vrctogether::{
    api::{Failure, Library},
    links::AvatarId,
};

#[derive(Clone, Copy)]
pub(in super::super) struct Timing {
    pub library_refresh: Duration,
    pub switch_delay: Duration,
    pub retry_cooldown: Duration,
}

impl Timing {
    pub const DEFAULT: Self = Self {
        library_refresh: Duration::from_secs(60),
        switch_delay: Duration::from_secs(5),
        retry_cooldown: Duration::from_secs(30),
    };
}

pub(super) struct AutoRefresh {
    timing: Timing,
    job: Job<std::result::Result<Library, Failure>>,
    pending: Option<Library>,
    next: Instant,
    last_attempt: Instant,
    stopped: bool,
    switch_retry: bool,
}

impl AutoRefresh {
    pub fn new(timing: Timing, now: Instant) -> Self {
        Self {
            timing,
            job: Job::default(),
            pending: None,
            next: now + timing.library_refresh,
            last_attempt: now,
            stopped: false,
            switch_retry: false,
        }
    }

    pub fn schedule_soon(&mut self, now: Instant) {
        self.last_attempt = now;
        self.next = now + self.timing.retry_cooldown;
    }

    pub fn reset(&mut self, now: Instant) {
        self.job.cancel();
        self.pending = None;
        self.stopped = false;
        self.switch_retry = false;
        self.last_attempt = now;
        self.next = now + self.timing.library_refresh;
    }

    pub fn next_due(&self) -> Instant {
        self.next
    }

    pub fn can_start(&self) -> bool {
        !self.stopped && !self.job.busy()
    }

    pub fn on_unlisted_avatar(&mut self, now: Instant) {
        if self.stopped {
            return;
        }
        let earliest =
            (self.last_attempt + self.timing.retry_cooldown).max(now + self.timing.switch_delay);
        self.next = self.next.min(earliest);
        self.switch_retry = true;
    }

    pub fn start(&mut self, account: &Account, current: AvatarId) {
        let (api, user) = account.clone();
        let now = Instant::now();
        self.last_attempt = now;
        self.next = now + self.timing.library_refresh;
        self.job.start(async move {
            tokio::time::timeout(Duration::from_secs(90), api.library(&user, &current))
                .await
                .unwrap_or(Err(Failure::Timeout))
        });
    }

    pub async fn finish(
        &mut self,
    ) -> std::result::Result<std::result::Result<Library, Failure>, &'static str> {
        self.job.finish().await
    }

    pub fn take_pending(&mut self) -> Option<Library> {
        self.pending.take()
    }
}

fn same_owned_avatars(current: Option<&Arc<Library>>, incoming: &Library) -> bool {
    let mut existing = current
        .into_iter()
        .flat_map(|lib| lib.avatars.iter())
        .filter(|avatar| !avatar.public);
    for avatar in &incoming.avatars {
        if existing.next() != Some(avatar) {
            return false;
        }
    }
    existing.next().is_none()
}

impl Sharing {
    pub(super) fn note_avatar_switch(&mut self, account: Option<&Account>, id: &AvatarId) {
        if !self.owned_enabled || account.is_none() {
            return;
        }
        let known = self
            .library
            .as_ref()
            .is_some_and(|lib| lib.avatars.iter().any(|avatar| avatar.id == *id));
        if !known {
            self.auto_refresh.on_unlisted_avatar(Instant::now());
        }
    }

    pub(super) async fn flush_pending_library(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
    ) -> Result<()> {
        if self.pending.is_some() {
            return Ok(());
        }
        if let Some(fresh) = self.auto_refresh.take_pending() {
            self.apply_refreshed_library(ui, channel, fresh).await?;
        }
        Ok(())
    }

    pub(super) async fn sync_public_disk(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
    ) -> Result<()> {
        if !self.public.busy()
            && self.pending.is_none()
            && self.public.reload_if_changed(ui).await?
        {
            if self.public.enabled() {
                self.previews.clear();
                self.public.merge(&mut self.library)?;
                self.publish(ui, channel, Publish::Catalog).await?;
            } else {
                self.list_event(ui)?;
            }
        }
        Ok(())
    }

    pub(super) async fn refresh_owned_for_edit(&mut self, account: Option<&Account>) -> Result<()> {
        if self.owned_enabled
            && account.is_some()
            && let Ok(fresh) = super::catalog::load(account, &self.snapshot.id).await
            && !fresh.avatars.is_empty()
        {
            self.library = Some(Arc::new(fresh));
            self.public.merge(&mut self.library)?;
        }
        Ok(())
    }

    async fn apply_refreshed_library(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        fresh: Library,
    ) -> Result<()> {
        if !self.owned_enabled || same_owned_avatars(self.library.as_ref(), &fresh) {
            return Ok(());
        }
        let mut next = (!fresh.avatars.is_empty()).then(|| Arc::new(fresh));
        self.public.merge(&mut next)?;
        self.previews.clear();
        self.library = next;
        if self.remembered {
            self.save(ui, false).await?;
        }
        self.publish(ui, channel, Publish::Catalog).await
    }

    pub(super) async fn library_done(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        result: std::result::Result<std::result::Result<Library, Failure>, &'static str>,
    ) -> Result<()> {
        match result {
            Ok(Ok(fresh)) => {
                self.auto_refresh.switch_retry = false;
                if !self.owned_enabled || same_owned_avatars(self.library.as_ref(), &fresh) {
                    return Ok(());
                }
                if self.pending.is_some() {
                    self.auto_refresh.pending = Some(fresh);
                    return Ok(());
                }
                self.apply_refreshed_library(ui, channel, fresh).await
            }
            Ok(Err(Failure::Expired)) => {
                self.auto_refresh.stopped = true;
                self.auto_refresh.switch_retry = false;
                Ok(())
            }
            Ok(Err(Failure::RateLimited(seconds))) => {
                let wait =
                    Duration::from_secs(seconds).max(self.auto_refresh.timing.library_refresh);
                self.auto_refresh.next = Instant::now() + wait;
                self.auto_refresh.switch_retry = false;
                Ok(())
            }
            Ok(Err(Failure::Forbidden)) => {
                if self.auto_refresh.switch_retry {
                    self.auto_refresh.switch_retry = false;
                    self.auto_refresh.next =
                        Instant::now() + self.auto_refresh.timing.retry_cooldown;
                }
                Ok(())
            }
            Ok(Err(
                Failure::Network
                | Failure::Timeout
                | Failure::Http(_)
                | Failure::Credentials
                | Failure::VerifyEmail
                | Failure::InvalidCode
                | Failure::Declined
                | Failure::Invalid,
            ))
            | Err(_) => {
                self.auto_refresh.switch_retry = false;
                Ok(())
            }
        }
    }

    pub(super) async fn load_connected_library(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        account: Option<&Account>,
    ) -> Result<std::result::Result<Library, String>> {
        let current = self.snapshot.id.clone();
        let request = catalog::load(account, &current);
        tokio::pin!(request);
        let mut heartbeat = protocol::heartbeat();
        loop {
            tokio::select! {
                biased;
                result = &mut request => return Ok(result),
                () = async {
                    match self.extras.next_deadline() {
                        Some(due) => sleep_until(due).await,
                        None => std::future::pending::<()>().await,
                    }
                } => self.extras.release_expired(&self.device, Instant::now()),
                _ = heartbeat.tick() => channel.send(&[0]).await?,
                frame = channel.receive() => {
                    let bytes = frame?;
                    if bytes != [0] {
                        let incoming = Request::read(&bytes, channel).await?;
                        if incoming.grant == self.grant {
                            match incoming.change {
                                Change::SetInputAxis(axis, value)
                                    if !value.is_finite() || value.abs() < 0.001 =>
                                {
                                    self.handle_input_axis(ui, channel, axis, 0.0).await?;
                                    continue;
                                }
                                Change::SetInputButton(button, false) => {
                                    self.handle_input_button(ui, channel, button, false).await?;
                                    continue;
                                }
                                Change::SetChatboxTyping(false) => {
                                    self.handle_chatbox_typing(ui, channel, false).await?;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                        Packet::Feedback { result: Feedback::Wait }.send(channel).await?;
                    }
                }
            }
        }
    }
}
