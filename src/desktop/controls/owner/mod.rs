mod permissions;

use super::{
    catalog::{self, Account},
    menu,
    previews::Previews,
    protocol::{
        self, Action, CONFIRM_LIMIT, Change, DURATION, Event, Feedback, Grant, INVALID, Interface,
        Packet, PublicAccess, Request, Result,
    },
    public::{self, Edit, Roster, Work},
    remember::Link,
    transport::{Channel, Invite, TIMEOUT},
};
use std::{sync::Arc, time::Duration};
use tokio::time::{Instant, sleep_until};
use vrctogether::{
    api::{Avatar, Library, MAX_AVATARS},
    links::AvatarId,
    osc::{self, Device, Endpoint, ParamValue, Snapshot},
};

const POLL: Duration = Duration::from_secs(1);
const SWITCH_LIMIT: Duration = Duration::from_secs(30);
const INPUT_GAP: Duration = Duration::from_millis(140);
const FLOAT_GAP: Duration = Duration::from_millis(60);

enum Pending {
    Toggle(String, bool, Instant),
    Param(String, ParamValue, Instant),
    Avatar(AvatarId, Instant),
}

enum Publish {
    Refresh,
    Grant,
    Edited { friend: bool },
}

struct Sharing {
    device: Device,
    snapshot: Snapshot,
    selected: Vec<String>,
    all_toggles: bool,
    owned_enabled: bool,
    library: Option<Arc<Library>>,
    public: Roster,
    menu_params: Vec<String>,
    menu_icons: Vec<String>,
    grant: Grant,
    revision: u32,
    pending: Option<Pending>,
    next_write: Instant,
    next_float: Instant,
    next_wear: Instant,
    refresh: Instant,
    previews: Previews,
    remembered: bool,
}

impl Sharing {
    async fn open(endpoint: Endpoint, ui: &Interface, account: Option<&Account>) -> Result<Self> {
        let device = Device::connect(endpoint).await?;
        let snapshot = device.snapshot().await?;
        let now = Instant::now();
        Ok(Self {
            device,
            snapshot,
            selected: vec![],
            all_toggles: false,
            owned_enabled: false,
            library: None,
            public: Roster::open(ui, account).await,
            menu_params: Vec::new(),
            menu_icons: Vec::new(),
            grant: [0; 16],
            revision: 1,
            pending: None,
            next_write: now,
            next_float: now,
            next_wear: now,
            refresh: now,
            previews: Previews::new(),
            remembered: false,
        })
    }

    async fn reply(ui: &Interface, channel: &mut Channel, result: Feedback) -> Result<()> {
        ui.emit(Event::Feedback { result })?;
        Packet::Feedback { result }.send(channel).await
    }

    fn list_event(&self, ui: &Interface) -> Result<()> {
        ui.emit(Event::PublicList {
            items: self.public.items(),
            revision: self.revision,
        })
    }

    async fn edit_public(
        &mut self,
        ui: &Interface,
        action: Action,
        channel: Option<&mut Channel>,
    ) -> Result<()> {
        let edit = match action {
            Action::AddPublic { value, revision } if revision == self.revision => {
                if let Err(message) = self.public.check_storage() {
                    return ui.error(message);
                }
                let Some(id) = AvatarId::from_input(&value) else {
                    return ui.error(public::BAD_LINK);
                };
                if let Err(error) = self.public.start(Work::Owner, id, &self.snapshot.id) {
                    return ui.error(public::message(error));
                }
                if channel.is_some() {
                    return Ok(());
                }
                match self.public.finish().await?.1 {
                    Ok(avatar) => Edit::Add(avatar),
                    Err(error) => return ui.error(public::message(error)),
                }
            }
            Action::RemovePublic { id, revision } if revision == self.revision => Edit::Remove(id),
            _ => return ui.error(osc::CHANGED),
        };
        self.apply_edit(ui, channel, edit, false).await
    }

    async fn apply_edit(
        &mut self,
        ui: &Interface,
        channel: Option<&mut Channel>,
        edit: Edit,
        friend: bool,
    ) -> Result<()> {
        let full = self.public.enabled()
            && matches!(edit, Edit::Add(_))
            && self
                .library
                .as_ref()
                .is_some_and(|lib| lib.avatars.len() >= MAX_AVATARS);
        let result = if full {
            Err(public::message(Feedback::ListFull).into())
        } else {
            self.public.edit(ui, edit).await
        };
        if let Err(message) = result {
            if friend && let Some(channel) = channel {
                return Self::reply(
                    ui,
                    channel,
                    if full {
                        Feedback::ListFull
                    } else {
                        Feedback::Unavailable
                    },
                )
                .await;
            }
            return ui.error(message);
        }
        if let Some(channel) = channel
            && self.public.enabled()
        {
            self.previews.clear();
            self.public.merge(&mut self.library)?;
            return self.publish(ui, channel, Publish::Edited { friend }).await;
        }
        self.list_event(ui)
    }

    async fn checked(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        work: Work,
        result: std::result::Result<Avatar, Feedback>,
    ) -> Result<()> {
        let avatar = match result {
            Ok(avatar) => avatar,
            Err(error) if work == Work::Owner => return ui.error(public::message(error)),
            Err(error) => return Self::reply(ui, channel, error).await,
        };
        if work != Work::Wear {
            return self
                .apply_edit(ui, Some(channel), Edit::Add(avatar), work == Work::Friend)
                .await;
        }
        self.device.check(&self.snapshot.id).await?;
        if !ui.actions.is_empty() {
            return Self::reply(ui, channel, Feedback::Wait).await;
        }
        if let Err(error) = self.public.select(ui, &avatar).await {
            return Self::reply(ui, channel, error).await;
        }
        self.wearing(ui, channel, avatar.id).await
    }

    async fn wearing(&mut self, ui: &Interface, channel: &mut Channel, id: AvatarId) -> Result<()> {
        self.next_wear = Instant::now() + Duration::from_secs(5);
        self.pending = Some(Pending::Avatar(id, Instant::now() + SWITCH_LIMIT));
        self.refresh = Instant::now() + Duration::from_millis(80);
        Self::reply(ui, channel, Feedback::Changing).await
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
        if matches!(request.change, Change::MenuIcon) {
            let data = self
                .menu_icons
                .get(index)
                .filter(|raw| menu::valid_icon(raw))
                .cloned()
                .unwrap_or_default();
            return Packet::MenuIcon {
                slot: request.slot,
                data,
            }
            .send(channel)
            .await;
        }
        if let Change::SetParam(ParamValue::Float(value)) = request.change {
            if now < self.next_float || matches!(self.pending, Some(Pending::Avatar(..))) {
                return Ok(());
            }
            self.next_float = now + FLOAT_GAP;
            let name = self.menu_params.get(index).ok_or(INVALID)?;
            self.device.check(&self.snapshot.id).await?;
            ui.permission.apply(|| {
                self.device
                    .set_param(&self.snapshot, name, ParamValue::Float(value))
            })?;
            self.refresh = Instant::now() + Duration::from_millis(120);
            return Ok(());
        }
        if self.pending.is_some() || self.public.busy() || now < self.next_write {
            return Self::reply(ui, channel, Feedback::Wait).await;
        }
        self.next_write = now + INPUT_GAP;
        match request.change {
            Change::AddPublic(id) => {
                if !self.public.can_add() {
                    return Self::reply(ui, channel, Feedback::Denied).await;
                }
                if self
                    .library
                    .as_ref()
                    .is_some_and(|lib| lib.avatars.iter().any(|item| item.id == id))
                {
                    return Self::reply(ui, channel, Feedback::AlreadyListed).await;
                }
                if let Err(error) = self.public.start(Work::Friend, id, &self.snapshot.id) {
                    return Self::reply(ui, channel, error).await;
                }
                return Ok(());
            }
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
            Change::SetParam(value) => {
                let name = self.menu_params.get(index).ok_or(INVALID)?;
                self.device.check(&self.snapshot.id).await?;
                ui.permission
                    .apply(|| self.device.set_param(&self.snapshot, name, value))?;
                self.pending = Some(Pending::Param(
                    name.clone(),
                    value,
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
                if avatar.public {
                    self.next_wear = now + Duration::from_secs(5);
                    if let Err(error) =
                        self.public
                            .start(Work::Wear, avatar.id.clone(), &self.snapshot.id)
                    {
                        return Self::reply(ui, channel, error).await;
                    }
                    return Ok(());
                }
                self.device.check(&self.snapshot.id).await?;
                ui.permission.apply(|| self.device.wear(&avatar.id))?;
                return self.wearing(ui, channel, avatar.id.clone()).await;
            }
            Change::Preview | Change::MenuIcon => return Err(INVALID.into()),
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
        if switched_avatar
            || !next.toggles.keys().eq(self.snapshot.toggles.keys())
            || !next.params.keys().eq(self.snapshot.params.keys())
        {
            if switched_avatar
                && self.library.is_none()
                && !self.public.can_add()
                && !self.all_toggles
                && !self.remembered
            {
                return Err(osc::CHANGED.into());
            }
            let switching = match self.pending.take() {
                Some(Pending::Avatar(target, _)) if target == next.id => Some(Feedback::Switched),
                Some(Pending::Avatar(..)) => Some(Feedback::Unchanged),
                _ => None,
            };
            if self.all_toggles {
                self.selected = next.toggles.keys().cloned().collect();
            } else if self.remembered {
                let link = ui.store.link()?.ok_or(INVALID)?;
                self.selected = link.access.as_ref().ok_or(INVALID)?.selection(&next);
            } else if switched_avatar {
                self.selected.clear();
            } else {
                self.selected.retain(|name| next.toggles.contains_key(name));
            }
            self.snapshot = next;
            self.publish(ui, channel, Publish::Refresh).await?;
            if let Some(status) = switching {
                Self::reply(ui, channel, status).await?;
            }
            return Ok(());
        }
        let changed = self
            .selected
            .iter()
            .any(|n| next.toggles.get(n) != self.snapshot.toggles.get(n));
        let params_changed = self.menu_params.iter().any(|n| {
            match (next.params.get(n), self.snapshot.params.get(n)) {
                (Some(a), Some(b)) => !a.approx_eq(*b),
                (None, None) => false,
                _ => true,
            }
        });
        self.snapshot = next;
        let result = match &self.pending {
            Some(Pending::Toggle(name, value, _))
                if self.snapshot.toggles.get(name) == Some(value) =>
            {
                Some(Feedback::Updated)
            }
            Some(Pending::Param(name, value, _))
                if self
                    .snapshot
                    .params
                    .get(name)
                    .is_some_and(|v| v.approx_eq(*value)) =>
            {
                Some(Feedback::Updated)
            }
            Some(
                Pending::Toggle(_, _, until)
                | Pending::Param(_, _, until)
                | Pending::Avatar(_, until),
            ) if *until <= Instant::now() => Some(Feedback::Unchanged),
            Some(Pending::Toggle(..) | Pending::Param(..)) => {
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
        if !self.menu_params.is_empty() && (params_changed || result.is_some()) {
            let values = self
                .menu_params
                .iter()
                .map(|name| self.snapshot.params.get(name).copied().ok_or(osc::CHANGED))
                .collect::<std::result::Result<_, _>>()?;
            Packet::ParamValues { values }.send(channel).await?;
        }
        if let Some(feedback) = result {
            self.pending = None;
            Self::reply(ui, channel, feedback).await?;
        }
        Ok(())
    }

    async fn live(
        &mut self,
        ui: &mut Interface,
        mut channel: Channel,
        account: Option<&Account>,
    ) -> Result<()> {
        let deadline = Instant::now() + DURATION;
        self.device.check(&self.snapshot.id).await?;
        self.publish(ui, &mut channel, Publish::Grant).await?;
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
                done = self.public.finish() => {
                    let (work, result) = done?;
                    let checked = self.checked(ui, &mut channel, work, result);
                    tokio::time::timeout_at(deadline, checked).await.map_err(|_| TIMEOUT)??;
                }
                packet = self.previews.finish() => packet?.send(&mut channel).await?,
                data = channel.receive() => {
                    let bytes = data?;
                    if bytes != [0] {
                        let request = Request::read(&bytes, &mut channel).await?;
                        self.command(ui, &mut channel, request).await?;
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
    let mut sharing = Sharing::open(endpoint, ui, account.as_ref()).await?;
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

pub(super) async fn edit(
    endpoint: Endpoint,
    account: Option<Account>,
    link: Arc<Link>,
    ui: &mut Interface,
) -> Result<()> {
    let access = link.access.as_ref().ok_or(INVALID)?;
    link.check(ui.user.as_ref())?;
    let mut sharing = Sharing::open(endpoint, ui, account.as_ref()).await?;
    sharing.remembered = true;
    sharing.all_toggles = access.all_toggles;
    sharing.owned_enabled = access.allows_owned();
    sharing.selected = access.selection(&sharing.snapshot);
    sharing.public.access = access.public;
    if !access.avatars.is_empty() {
        let library = Library::from_avatars(access.avatars.clone(), None)
            .map_err(vrctogether::api::Failure::message)?;
        sharing.library = Some(Arc::new(library));
    }
    sharing.prepare(ui, account.as_ref()).await?;
    sharing.save(ui, false).await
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
    let mut sharing = Sharing::open(endpoint, ui, account.as_ref()).await?;
    sharing.all_toggles = access.all_toggles;
    sharing.owned_enabled = access.allows_owned();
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
    sharing.public.access = access.public;
    sharing.public.merge(&mut sharing.library)?;
    sharing.live(ui, channel, account.as_ref()).await
}
