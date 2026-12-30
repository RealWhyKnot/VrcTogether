mod floats;
mod library;
mod looks;
mod osc_extras;
mod permissions;
pub(super) mod session;

pub(super) use library::Timing;
pub(super) use session::{edit, resume, run};

use super::{
    catalog::{self, Account, Restored},
    looks::LookStore,
    menu,
    previews::Previews,
    protocol::{
        self, Action, CONFIRM_LIMIT, Change, CompanionSignal, DURATION, Event, Feedback, Grant,
        INVALID, Interface, OscAccess, Packet, PublicAccess, Request, Result,
    },
    public::{Roster, Work},
    remember::Link,
    transport::{Channel, Invite, TIMEOUT},
};
use floats::FloatQueue;
use library::AutoRefresh;
use osc_extras::OscRuntime;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::Duration,
};
use tokio::time::{Instant, sleep_until};
use vrctogether::{
    api::Library,
    links::AvatarId,
    osc::{self, Device, Endpoint, ParamValue, Snapshot},
};

const POLL: Duration = Duration::from_secs(1);
const SWITCH_LIMIT: Duration = Duration::from_secs(30);
const INPUT_GAP: Duration = Duration::from_millis(60);
const MAX_TRANSIENT_POLLS: u8 = 4;

fn same_param_schema(a: &BTreeMap<String, ParamValue>, b: &BTreeMap<String, ParamValue>) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|((ka, va), (kb, vb))| ka == kb && va.matches_type(*vb))
}

enum Pending {
    Toggle(String, bool, Instant),
    Param(String, ParamValue, Instant),
    Avatar(AvatarId, Instant),
}

enum Publish {
    Refresh,
    Grant,
    Catalog,
    Edited { friend: bool },
}

struct Sharing {
    device: Device,
    snapshot: Snapshot,
    selected: Vec<String>,
    all_toggles: bool,
    owned_enabled: bool,
    osc: OscAccess,
    extras: OscRuntime,
    library: Option<Arc<Library>>,
    public: Roster,
    menu_params: Vec<String>,
    menu_icons: Vec<String>,
    menu_stamp: menu::FileStamp,
    grant: Grant,
    revision: u32,
    pending: Option<Pending>,
    floats: FloatQueue,
    poll_errors: u8,
    next_write: Instant,
    next_wear: Instant,
    refresh: Instant,
    auto_refresh: AutoRefresh,
    previews: Previews,
    remembered: bool,
    looks: LookStore,
    baseline: BTreeMap<String, ParamValue>,
    baseline_avatar: Option<AvatarId>,
    last_looks: Vec<String>,
    last_can_restore: bool,
    preset_queue: VecDeque<(String, ParamValue)>,
    preset_due: Instant,
}

impl Drop for Sharing {
    fn drop(&mut self) {
        self.extras.release_all(&self.device);
    }
}

impl Sharing {
    async fn open(
        endpoint: Endpoint,
        ui: &Interface,
        account: Option<&Account>,
        timing: Timing,
    ) -> Result<Self> {
        let device = Device::connect(endpoint).await?;
        let snapshot = device.snapshot().await?;
        let now = Instant::now();
        let looks = LookStore::open(ui.store.base_dir(), ui.user.as_ref());
        Ok(Self {
            device,
            snapshot,
            selected: vec![],
            all_toggles: false,
            owned_enabled: false,
            osc: OscAccess::default(),
            extras: OscRuntime::new(now),
            library: None,
            public: Roster::open(ui, account).await,
            menu_params: Vec::new(),
            menu_icons: Vec::new(),
            menu_stamp: menu::FileStamp::default(),
            grant: [0; 16],
            revision: 1,
            pending: None,
            floats: FloatQueue::default(),
            poll_errors: 0,
            next_write: now,
            next_wear: now,
            refresh: now,
            auto_refresh: AutoRefresh::new(timing, now),
            previews: Previews::new(),
            remembered: false,
            looks,
            baseline: BTreeMap::new(),
            baseline_avatar: None,
            last_looks: Vec::new(),
            last_can_restore: false,
            preset_queue: VecDeque::new(),
            preset_due: now,
        })
    }

    async fn write_float(&mut self, ui: &Interface, index: usize, value: f32) -> Result<()> {
        let name = self.menu_params.get(index).ok_or(INVALID)?;
        if let Err(err) = self.device.check(&self.snapshot.id).await {
            if err == osc::CHANGED {
                self.floats.clear();
                self.refresh = Instant::now();
                return Ok(());
            }
            return Err(err.into());
        }
        ui.permission.apply(|| {
            self.device
                .set_param(&self.snapshot, name, ParamValue::Float(value))
        })?;
        self.refresh = self
            .refresh
            .min(Instant::now() + Duration::from_millis(120));
        Ok(())
    }

    async fn flush_floats(&mut self, ui: &Interface) -> Result<()> {
        if matches!(self.pending, Some(Pending::Avatar(..))) {
            self.floats.clear();
            return Ok(());
        }
        let due = self.floats.take_due(Instant::now());
        for (slot, value) in due {
            self.write_float(ui, usize::from(slot), value).await?;
        }
        Ok(())
    }

    async fn reply(ui: &Interface, channel: &mut Channel, result: Feedback) -> Result<()> {
        ui.emit(Event::Feedback { result })?;
        Packet::Feedback { result }.send(channel).await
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
        match request.change {
            Change::RestoreLook => return self.restore_baseline(ui, Some(channel)).await,
            Change::ApplyLook => return self.apply_look(ui, Some(channel), index).await,
            Change::SaveLook(name) => return self.save_look(ui, Some(channel), &name).await,
            Change::DeleteLook => return self.delete_look(ui, Some(channel), index).await,
            Change::PushHome(link, name) => {
                self.handle_remote_home(ui, link, name);
                return Ok(());
            }
            Change::PushRoom(link, _) => {
                self.handle_remote_room(ui, link);
                return Ok(());
            }
            Change::SetHeight(meters) => return self.handle_set_height(ui, channel, meters).await,
            Change::SendChatbox(msg) => return self.handle_chatbox(ui, channel, msg).await,
            Change::SetChatboxTyping(typing) => {
                return self.handle_chatbox_typing(ui, channel, typing).await;
            }
            Change::SetInputAxis(axis, value) => {
                return self.handle_input_axis(ui, channel, axis, value).await;
            }
            Change::SetInputButton(button, pressed) => {
                return self.handle_input_button(ui, channel, button, pressed).await;
            }
            Change::SetCameraMode(mode) => return self.handle_camera_mode(ui, channel, mode).await,
            Change::TriggerCameraAction(action) => {
                return self.handle_camera_action(ui, channel, action).await;
            }
            Change::SetCameraToggle(toggle, enabled) => {
                return self
                    .handle_camera_toggle(ui, channel, toggle, enabled)
                    .await;
            }
            Change::SetCameraSlider(slider, value) => {
                return self.handle_camera_slider(ui, channel, slider, value).await;
            }
            Change::SetDollyPlay(play) => return self.handle_dolly_play(ui, channel, play).await,
            Change::PlayDollyDelayed(seconds) => {
                return self.handle_dolly_delayed(ui, channel, seconds).await;
            }
            _ => {}
        }
        if let Change::SetParam(ParamValue::Float(value)) = request.change {
            if matches!(self.pending, Some(Pending::Avatar(..))) {
                return Ok(());
            }
            if index >= self.menu_params.len() {
                return Err(INVALID.into());
            }
            if self.floats.push(request.slot, value, now) {
                self.write_float(ui, index, value).await?;
            }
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
                if avatar.public || avatar.favorite {
                    self.next_wear = now + Duration::from_secs(5);
                    let work = if avatar.favorite {
                        Work::WearFavorite
                    } else {
                        Work::Wear
                    };
                    if let Err(error) =
                        self.public
                            .start(work, avatar.id.clone(), &self.snapshot.id)
                    {
                        return Self::reply(ui, channel, error).await;
                    }
                    return Ok(());
                }
                self.device.check(&self.snapshot.id).await?;
                ui.permission.apply(|| self.device.wear(&avatar.id))?;
                return self.wearing(ui, channel, avatar.id.clone()).await;
            }
            Change::Preview
            | Change::MenuIcon
            | Change::RestoreLook
            | Change::ApplyLook
            | Change::SaveLook(_)
            | Change::DeleteLook
            | Change::PushHome(_, _)
            | Change::PushRoom(_, _)
            | Change::SetHeight(_)
            | Change::SendChatbox(_)
            | Change::SetChatboxTyping(_)
            | Change::SetInputAxis(_, _)
            | Change::SetInputButton(_, _)
            | Change::SetCameraMode(_)
            | Change::TriggerCameraAction(_)
            | Change::SetCameraToggle(_, _)
            | Change::SetCameraSlider(_, _)
            | Change::SetDollyPlay(_)
            | Change::PlayDollyDelayed(_) => return Err(INVALID.into()),
        }
        self.refresh = Instant::now() + Duration::from_millis(80);
        Ok(())
    }

    async fn refresh(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        account: Option<&Account>,
    ) -> Result<()> {
        let next = match self.device.snapshot().await {
            Ok(snapshot) => {
                self.poll_errors = 0;
                snapshot
            }
            Err(_) if matches!(&self.pending, Some(Pending::Avatar(_, until)) if *until > Instant::now()) =>
            {
                self.refresh = Instant::now() + Duration::from_millis(500);
                return Ok(());
            }
            Err(osc::UNREADABLE | osc::CHANGED) if self.poll_errors < MAX_TRANSIENT_POLLS => {
                self.poll_errors += 1;
                self.refresh = Instant::now() + Duration::from_millis(350);
                return Ok(());
            }
            Err(message) => return Err(message.into()),
        };
        self.refresh = Instant::now() + POLL;
        let switched_avatar = next.id != self.snapshot.id;
        let stamp = menu::file_stamp(
            &ui.store.menus_dir(),
            &ui.log_dir,
            ui.user.as_ref(),
            &next.id,
        );
        if !switched_avatar
            && let Some(Pending::Avatar(_, until)) = &self.pending
            && *until > Instant::now()
        {
            self.refresh = Instant::now() + Duration::from_millis(500);
            return Ok(());
        }
        if switched_avatar
            || stamp != self.menu_stamp
            || !next.toggles.keys().eq(self.snapshot.toggles.keys())
            || !same_param_schema(&next.params, &self.snapshot.params)
        {
            if switched_avatar
                && self.library.is_none()
                && !self.public.can_add()
                && !self.all_toggles
                && !self.osc.any()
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
                let link = ui
                    .link_id
                    .as_deref()
                    .and_then(|id| ui.store.get(id).ok().flatten())
                    .or_else(|| ui.store.link().ok().flatten())
                    .ok_or(INVALID)?;
                self.selected = link.access.as_ref().ok_or(INVALID)?.selection(&next);
            } else if switched_avatar {
                self.selected.clear();
            } else {
                self.selected.retain(|name| next.toggles.contains_key(name));
            }
            let waiting_params = switched_avatar && next.params.is_empty();
            self.snapshot = next;
            if switched_avatar {
                self.note_avatar_switch(account, &self.snapshot.id.clone());
            }
            self.publish(ui, channel, Publish::Refresh).await?;
            if waiting_params {
                self.refresh = Instant::now() + Duration::from_millis(250);
            }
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
        let toggle_done = result.is_some() && matches!(self.pending, Some(Pending::Toggle(..)));
        if changed || toggle_done {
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
            if matches!(feedback, Feedback::Updated) {
                self.next_write = Instant::now();
            }
            Self::reply(ui, channel, feedback).await?;
        }
        if self.can_restore() != self.last_can_restore {
            self.publish_looks(ui, Some(channel)).await?;
        }
        self.sync_osc_extras(ui, channel).await?;
        self.sync_public_disk(ui, channel).await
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
            self.flush_pending_library(ui, &mut channel).await?;
            tokio::select! {
                biased;
                () = sleep_until(deadline) => return Err(TIMEOUT.into()),
                action = ui.actions.recv() => {
                    let update = self.update(ui, &mut channel, account, action.ok_or(INVALID)?);
                    tokio::time::timeout_at(deadline, update).await.map_err(|_| TIMEOUT)??;
                }
                _ = heartbeat.tick() => channel.send(&[0]).await?,
                () = async {
                    match self.floats.next_due() {
                        Some(due) => sleep_until(due).await,
                        None => std::future::pending::<()>().await,
                    }
                } => self.flush_floats(ui).await?,
                () = async {
                    match self.extras.next_deadline() {
                        Some(due) => sleep_until(due).await,
                        None => std::future::pending::<()>().await,
                    }
                } => self.extras.release_expired(&self.device, Instant::now()),
                () = sleep_until(self.preset_due), if !self.preset_queue.is_empty() => {
                    self.flush_preset_step(ui).await?;
                }
                () = sleep_until(self.refresh) => self.refresh(ui, &mut channel, account).await?,
                () = sleep_until(self.auto_refresh.next_due()), if self.owned_enabled && account.is_some() && self.auto_refresh.can_start() && self.pending.is_none() => {
                    if let Some(acct) = account {
                        self.auto_refresh.start(acct, self.snapshot.id.clone());
                    }
                }
                done = self.auto_refresh.finish() => {
                    let applied = self.library_done(ui, &mut channel, done);
                    tokio::time::timeout_at(deadline, applied).await.map_err(|_| TIMEOUT)??;
                }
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
