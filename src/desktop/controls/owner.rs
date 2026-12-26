use super::{
    catalog::{self, Account},
    previews::Previews,
    protocol::{
        self, Action, CONFIRM_LIMIT, Change, Choice, DURATION, Event, Feedback, Grant, INVALID,
        Interface, Menu, Packet, Request, Result,
    },
    remember::{Access, Link, WRONG_USER},
    transport::{Channel, Invite, TIMEOUT},
};
use std::{collections::HashSet, sync::Arc, time::Duration};
use tokio::time::{Instant, sleep_until};
use vrctogether::{
    api::Library,
    links::AvatarId,
    osc::{self, Device, Endpoint, Snapshot},
};

const CHOOSE: &str = "Choose toggles or allow avatar changes.";
const POLL: Duration = Duration::from_secs(1);
const SWITCH_LIMIT: Duration = Duration::from_secs(30);
const INPUT_GAP: Duration = Duration::from_millis(140);

enum Pending {
    Toggle(String, bool, Instant),
    Avatar(AvatarId, Instant),
}

struct Sharing {
    device: Device,
    snapshot: Snapshot,
    selected: Vec<String>,
    library: Option<Arc<Library>>,
    grant: Grant,
    revision: u32,
    pending: Option<Pending>,
    next_write: Instant,
    next_wear: Instant,
    refresh: Instant,
    previews: Previews,
    remembered: bool,
}

impl Sharing {
    async fn open(endpoint: Endpoint) -> Result<Self> {
        let device = Device::connect(endpoint).await?;
        let snapshot = device.snapshot().await?;
        let now = Instant::now();
        Ok(Self {
            device,
            snapshot,
            selected: vec![],
            library: None,
            grant: [0; 16],
            revision: 1,
            pending: None,
            next_write: now,
            next_wear: now,
            refresh: now,
            previews: Previews::new(),
            remembered: false,
        })
    }

    fn choose(&self, ui: &Interface, live: bool, avatars: bool) -> Result<()> {
        ui.emit(Event::Choose {
            avatar: self.snapshot.id.clone(),
            toggles: self
                .snapshot
                .toggles
                .iter()
                .map(|(key, v)| (key.clone(), *v))
                .collect(),
            selected: self.selected.clone(),
            avatars,
            live,
            revision: self.revision,
        })
    }

    fn select(&mut self, names: Vec<String>, revision: u32, avatars: bool) -> Result<()> {
        if revision != self.revision || names.len() > self.snapshot.toggles.len() {
            return Err(osc::CHANGED.into());
        }
        let mut seen = HashSet::new();
        if !names
            .iter()
            .all(|name| self.snapshot.toggles.contains_key(name) && seen.insert(name))
        {
            return Err(osc::CHANGED.into());
        }
        if names.is_empty() && !avatars && !self.remembered {
            return Err(CHOOSE.into());
        }
        self.selected = names;
        if !avatars {
            self.previews.clear();
            self.library = None;
        }
        Ok(())
    }

    async fn prepare(&mut self, ui: &mut Interface, account: Option<&Account>) -> Result<()> {
        self.choose(ui, false, false)?;
        loop {
            let action = ui.actions.recv().await;
            if let Some(Action::Scan {
                selection,
                avatars,
                revision,
            }) = action
            {
                if revision != self.revision || selection.len() > self.snapshot.toggles.len() {
                    ui.error(osc::CHANGED)?;
                    continue;
                }
                let next = self.device.snapshot().await?;
                self.selected = selection
                    .into_iter()
                    .filter(|key| {
                        next.id == self.snapshot.id
                            && next.toggles.contains_key(key)
                            && self.snapshot.toggles.contains_key(key)
                    })
                    .collect();
                self.snapshot = next;
                self.revision += 1;
                self.choose(ui, false, avatars && account.is_some())?;
                continue;
            }
            let Some(Action::Share {
                selection,
                avatars,
                revision,
            }) = action
            else {
                return Err(INVALID.into());
            };
            if let Err(message) = self.select(selection, revision, avatars) {
                ui.error(message)?;
                continue;
            }
            self.device.check(&self.snapshot.id).await?;
            if avatars {
                ui.emit(Event::Loading { library: true })?;
                let library = match catalog::load(account, &self.snapshot.id).await {
                    Ok(library) if !library.avatars.is_empty() => library,
                    result => {
                        self.choose(ui, false, false)?;
                        ui.error(result.err().unwrap_or_else(|| catalog::EMPTY.into()))?;
                        continue;
                    }
                };
                self.library = Some(Arc::new(library));
                self.device.check(&self.snapshot.id).await?;
            }
            return Ok(());
        }
    }

    fn values(&self) -> Result<Vec<(String, bool)>> {
        self.selected
            .iter()
            .map(|name| {
                self.snapshot
                    .toggles
                    .get(name)
                    .map(|value| (name.clone(), *value))
                    .ok_or_else(|| osc::CHANGED.into())
            })
            .collect()
    }

    async fn save(&self, ui: &Interface, first: bool) -> Result<()> {
        let mut link = if first {
            let mut secret = [0; 32];
            getrandom::fill(&mut secret).map_err(|_| INVALID)?;
            Link {
                secret,
                access: Some(Access::new(ui.user.clone().ok_or(WRONG_USER)?)),
            }
        } else {
            ui.store.link()?.ok_or(INVALID)?.as_ref().clone()
        };
        link.check(ui.user.as_ref())?;
        let access = link.access.as_mut().ok_or(INVALID)?;
        access.update(&self.snapshot.id, &self.selected, self.library.as_deref());
        ui.store.save(link, &ui.permission).await
    }

    async fn publish(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        fresh_library: bool,
    ) -> Result<()> {
        let toggles = self.values()?;
        let current = self.library.as_ref().and_then(|library| {
            library
                .avatars
                .iter()
                .position(|avatar| avatar.id == self.snapshot.id)
                .and_then(|slot| u16::try_from(slot).ok())
        });
        getrandom::fill(&mut self.grant).map_err(|_| INVALID)?;
        let packet = if self.library.is_some() && !fresh_library {
            Packet::Selection {
                grant: self.grant,
                toggles,
                current,
            }
        } else {
            let mut menu = Menu {
                toggles,
                avatars: vec![],
                current,
            };
            if let Some(library) = &self.library {
                menu.avatars = library
                    .avatars
                    .iter()
                    .map(|avatar| Choice {
                        name: avatar.name.clone(),
                        purchased: avatar.purchased,
                        preview: avatar.has_image(),
                    })
                    .collect();
            }
            if !menu.valid()
                || (!self.remembered && menu.toggles.is_empty() && menu.avatars.is_empty())
            {
                return Err(CHOOSE.into());
            }
            Packet::Access {
                grant: self.grant,
                menu,
            }
        };
        self.previews.cancel();
        if matches!(self.pending, Some(Pending::Toggle(..))) {
            self.pending = None;
        }
        self.revision += 1;
        self.choose(ui, true, self.library.is_some())?;
        packet.send(channel).await
    }

    async fn reply(ui: &Interface, channel: &mut Channel, result: Feedback) -> Result<()> {
        ui.emit(Event::Feedback { result })?;
        Packet::Feedback { result }.send(channel).await
    }

    async fn command(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        request: Request,
    ) -> Result<()> {
        if request.grant != self.grant {
            return Ok(());
        }
        let index = usize::from(request.slot);
        let now = Instant::now();
        if matches!(request.change, Change::Preview) {
            let library = self.library.as_ref().ok_or(INVALID)?;
            return self.previews.request(library, channel, request.slot).await;
        }
        if self.pending.is_some() || now < self.next_write {
            return Self::reply(ui, channel, Feedback::Wait).await;
        }
        self.next_write = now + INPUT_GAP;
        match request.change {
            Change::Set(enabled) => {
                let name = self.selected.get(index).ok_or(INVALID)?;
                self.device.check(&self.snapshot.id).await?;
                ui.permission
                    .apply(|| self.device.set(&self.snapshot, name, enabled))?;
                self.pending = Some(Pending::Toggle(
                    name.clone(),
                    enabled,
                    Instant::now() + Duration::from_secs(2),
                ));
            }
            Change::Wear => {
                let avatar = self
                    .library
                    .as_ref()
                    .and_then(|lib| lib.avatars.get(index))
                    .ok_or(INVALID)?;
                if self.snapshot.id == avatar.id || self.next_wear > now {
                    return Self::reply(ui, channel, Feedback::Wait).await;
                }
                self.device.check(&self.snapshot.id).await?;
                ui.permission.apply(|| self.device.wear(&avatar.id))?;
                self.next_wear = Instant::now() + Duration::from_secs(5);
                self.pending = Some(Pending::Avatar(
                    avatar.id.clone(),
                    Instant::now() + SWITCH_LIMIT,
                ));
                Self::reply(ui, channel, Feedback::Changing).await?;
            }
            Change::Preview => return Err(INVALID.into()),
        }
        self.refresh = Instant::now() + Duration::from_millis(80);
        Ok(())
    }

    async fn refresh(&mut self, ui: &Interface, channel: &mut Channel) -> Result<()> {
        let next = match self.device.snapshot().await {
            Ok(snapshot) => snapshot,
            Err(_) if matches!(&self.pending, Some(Pending::Avatar(_, until)) if *until > Instant::now()) =>
            {
                self.refresh = Instant::now() + Duration::from_millis(500);
                return Ok(());
            }
            Err(message) => return Err(message.into()),
        };
        self.refresh = Instant::now() + POLL;
        let switched_avatar = next.id != self.snapshot.id;
        if !switched_avatar
            && let Some(Pending::Avatar(_, until)) = &self.pending
            && *until > Instant::now()
        {
            self.refresh = Instant::now() + Duration::from_millis(500);
            return Ok(());
        }
        if switched_avatar || !next.toggles.keys().eq(self.snapshot.toggles.keys()) {
            if switched_avatar && self.library.is_none() && !self.remembered {
                return Err(osc::CHANGED.into());
            }
            let switching = match self.pending.take() {
                Some(Pending::Avatar(target, _)) if target == next.id => Some(Feedback::Switched),
                Some(Pending::Avatar(..)) => Some(Feedback::Unchanged),
                _ => None,
            };
            if self.remembered {
                let link = ui.store.link()?.ok_or(INVALID)?;
                self.selected = link.access.as_ref().ok_or(INVALID)?.selection(&next);
            } else if switched_avatar {
                self.selected.clear();
            } else {
                self.selected.retain(|name| next.toggles.contains_key(name));
            }
            self.snapshot = next;
            self.publish(ui, channel, false).await?;
            if let Some(status) = switching {
                Self::reply(ui, channel, status).await?;
            }
            return Ok(());
        }
        let changed = self
            .selected
            .iter()
            .any(|n| next.toggles.get(n) != self.snapshot.toggles.get(n));
        self.snapshot = next;
        let result = match &self.pending {
            Some(Pending::Toggle(name, value, _))
                if self.snapshot.toggles.get(name) == Some(value) =>
            {
                Some(Feedback::Updated)
            }
            Some(Pending::Toggle(_, _, until) | Pending::Avatar(_, until))
                if *until <= Instant::now() =>
            {
                Some(Feedback::Unchanged)
            }
            Some(Pending::Toggle(..)) => {
                self.refresh = Instant::now() + Duration::from_millis(180);
                None
            }
            _ => None,
        };
        if changed || result.is_some() {
            let values = self
                .selected
                .iter()
                .map(|name| self.snapshot.toggles.get(name).copied().ok_or(osc::CHANGED))
                .collect::<std::result::Result<_, _>>()?;
            Packet::Values { values }.send(channel).await?;
            ui.emit(Event::Values {
                values: self.snapshot.toggles.values().copied().collect(),
            })?;
        }
        if let Some(feedback) = result {
            self.pending = None;
            Self::reply(ui, channel, feedback).await?;
        }
        Ok(())
    }

    async fn update(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        account: Option<&Account>,
        action: Action,
    ) -> Result<()> {
        let Action::Share {
            selection,
            avatars,
            revision,
        } = action
        else {
            return Err(INVALID.into());
        };
        if revision != self.revision {
            return ui.error(osc::CHANGED);
        }
        let added = if avatars && self.library.is_none() {
            match catalog::connected(account, &self.snapshot.id, channel).await {
                Ok(library) if !library.avatars.is_empty() => Some(Arc::new(library)),
                result => return ui.error(result.err().unwrap_or_else(|| catalog::EMPTY.into())),
            }
        } else {
            None
        };
        if let Err(message) = self.select(selection, revision, avatars) {
            return ui.error(message);
        }
        let fresh = added.is_some();
        if fresh {
            self.library = added;
        }
        self.device.check(&self.snapshot.id).await?;
        if self.remembered {
            self.save(ui, false).await?;
        }
        self.publish(ui, channel, fresh).await
    }

    async fn live(
        &mut self,
        ui: &mut Interface,
        mut channel: Channel,
        account: Option<&Account>,
    ) -> Result<()> {
        let deadline = Instant::now() + DURATION;
        self.device.check(&self.snapshot.id).await?;
        self.publish(ui, &mut channel, true).await?;
        let mut heartbeat = protocol::heartbeat();
        loop {
            tokio::select! {
                biased;
                () = sleep_until(deadline) => return Err(TIMEOUT.into()),
                action = ui.actions.recv() => {
                    let update = self.update(ui, &mut channel, account, action.ok_or(INVALID)?);
                    tokio::time::timeout_at(deadline, update).await.map_err(|_| TIMEOUT)??;
                }
                _ = heartbeat.tick() => channel.send(&[0]).await?,
                () = sleep_until(self.refresh) => self.refresh(ui, &mut channel).await?,
                packet = self.previews.finish() => packet?.send(&mut channel).await?,
                data = channel.receive() => {
                    let bytes = data?;
                    if bytes != [0] {
                        self.command(ui, &mut channel, Request::parse(&bytes)?).await?;
                    }
                }
            }
        }
    }
}

async fn confirm(ui: &mut Interface, channel: &mut Channel) -> Result<bool> {
    let deadline = Instant::now() + CONFIRM_LIMIT;
    let mut heartbeat = protocol::heartbeat();
    let allowed = channel.can_remember && ui.user.is_some();
    ui.emit(Event::Confirm {
        number: channel.number.clone(),
        owner: true,
        remember: allowed,
    })?;
    loop {
        tokio::select! {
            () = sleep_until(deadline) => return Err("Approval timed out. Create a new invite.".into()),
            _ = heartbeat.tick() => channel.send(&[0]).await?,
            action = ui.actions.recv() => return match action {
                Some(Action::Approve { number, remember }) if number == channel.number && (!remember || allowed) => Ok(remember),
                _ => Err(INVALID.into()),
            },
            data = channel.receive() => if data? != [0] { return Err(INVALID.into()) },
        }
    }
}

pub(super) async fn run(
    relay: &str,
    endpoint: Endpoint,
    account: Option<Account>,
    ui: &mut Interface,
) -> Result<()> {
    let mut sharing = Sharing::open(endpoint).await?;
    sharing.prepare(ui, account.as_ref()).await?;
    ui.emit(Event::Loading { library: false })?;
    let invite = Invite::create(relay).await?;
    ui.emit(Event::Invite {
        code: invite.code(),
    })?;
    let mut channel = invite.pair(true, false).await?;
    if confirm(ui, &mut channel).await? {
        sharing.device.check(&sharing.snapshot.id).await?;
        sharing.save(ui, true).await?;
        sharing.remembered = true;
        let secret = ui.store.link()?.ok_or(INVALID)?.secret;
        ui.emit(Event::Remembered)?;
        Packet::Remember { secret }.send(&mut channel).await?;
    }
    sharing.live(ui, channel, account.as_ref()).await
}

pub(super) async fn resume(
    relay: &str,
    endpoint: Endpoint,
    account: Option<Account>,
    agent: Option<String>,
    link: Arc<Link>,
    ui: &mut Interface,
) -> Result<()> {
    let access = link.access.as_ref().ok_or(INVALID)?;
    link.check(ui.user.as_ref())?;
    let mut channel = Invite::resume(relay, link.secret, true).await?;
    let mut sharing = Sharing::open(endpoint).await?;
    sharing.selected = access.selection(&sharing.snapshot);
    sharing.remembered = true;
    sharing.library = catalog::restore(
        &link,
        &sharing.snapshot.id,
        account.as_ref(),
        agent,
        ui,
        &mut channel,
    )
    .await?;
    sharing.live(ui, channel, account.as_ref()).await
}
