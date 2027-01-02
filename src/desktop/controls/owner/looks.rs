use super::{
    Action, Change, Channel, CompanionSignal, Event, Feedback, INPUT_GAP, INVALID, Interface,
    Packet, Pending, Result, Sharing, osc,
};
use std::collections::{BTreeMap, HashSet};
use tokio::time::Instant;
use vrctogether::{links::Launch, osc::ParamValue};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LookOrigin {
    Owner,
    Guest,
}

impl Sharing {
    pub(super) fn allows_looks(&self) -> bool {
        !self.menu_params.is_empty() || !self.selected.is_empty()
    }

    pub(super) async fn handle_guest_look(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        change: Change,
        index: usize,
    ) -> Result<()> {
        if !self.allows_looks() {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        match change {
            Change::RestoreLook => {
                self.restore_baseline(ui, Some(channel), LookOrigin::Guest)
                    .await
            }
            Change::ApplyLook => {
                self.apply_look(ui, Some(channel), index, LookOrigin::Guest)
                    .await
            }
            Change::SaveLook(name) => {
                self.save_look(ui, Some(channel), &name, LookOrigin::Guest)
                    .await
            }
            Change::DeleteLook => {
                self.delete_look(ui, Some(channel), index, LookOrigin::Guest)
                    .await
            }
            _ => Err(INVALID.into()),
        }
    }

    pub(super) fn controllable_params(&self) -> Vec<String> {
        if !self.menu_params.is_empty() {
            let mut seen = HashSet::new();
            self.menu_params
                .iter()
                .filter(|name| seen.insert((*name).clone()))
                .cloned()
                .collect()
        } else {
            self.selected.clone()
        }
    }

    pub(super) fn capture_current_look(&self) -> BTreeMap<String, ParamValue> {
        let mut out = BTreeMap::new();
        for name in self.controllable_params() {
            if let Some(&value) = self.snapshot.params.get(&name) {
                if value.is_valid() {
                    out.insert(name, value);
                }
            } else if let Some(&enabled) = self.snapshot.toggles.get(&name) {
                out.insert(name, ParamValue::Bool(enabled));
            }
        }
        out
    }

    pub(super) fn reset_baseline(&mut self) {
        self.baseline = self.capture_current_look();
        self.preset_queue.clear();
    }

    pub(super) fn can_restore(&self) -> bool {
        if self.baseline.is_empty() {
            return false;
        }
        let names = self.controllable_params();
        let allowed_set: HashSet<&str> = names.iter().map(String::as_str).collect();
        self.baseline.iter().any(|(name, base)| {
            if !allowed_set.contains(name.as_str()) {
                return false;
            }
            let current = self.snapshot.params.get(name).copied().or_else(|| {
                self.snapshot
                    .toggles
                    .get(name)
                    .copied()
                    .map(ParamValue::Bool)
            });
            current.is_some_and(|val| !val.approx_eq(*base))
        })
    }

    pub(super) async fn publish_looks(
        &mut self,
        ui: &Interface,
        channel: Option<&mut Channel>,
    ) -> Result<()> {
        self.send_looks(ui, channel, false).await
    }

    async fn send_looks(
        &mut self,
        ui: &Interface,
        channel: Option<&mut Channel>,
        acknowledge: bool,
    ) -> Result<()> {
        let looks = self.looks.names(&self.snapshot.id);
        let can_restore = self.can_restore();
        let (wire_looks, wire_restore) = if self.allows_looks() {
            (looks.clone(), can_restore)
        } else {
            (Vec::new(), false)
        };
        let wire_changed = wire_looks != self.last_looks || wire_restore != self.last_can_restore;
        if !acknowledge && !wire_changed {
            return Ok(());
        }
        self.last_looks = wire_looks.clone();
        self.last_can_restore = wire_restore;
        ui.emit(Event::Looks {
            looks,
            can_restore,
            revision: self.revision,
        })?;
        if let Some(channel) = channel
            && (wire_changed || (acknowledge && self.allows_looks()))
        {
            Packet::Looks {
                looks: wire_looks,
                can_restore: wire_restore,
            }
            .send(channel)
            .await?;
        }
        Ok(())
    }

    pub(super) async fn save_look(
        &mut self,
        ui: &Interface,
        channel: Option<&mut Channel>,
        name: &str,
        origin: LookOrigin,
    ) -> Result<()> {
        let values = self.capture_current_look();
        if let Err(err) = self
            .looks
            .save_look_async(&self.snapshot.id, name, values)
            .await
        {
            if origin == LookOrigin::Guest
                && let Some(channel) = channel
            {
                return Self::reply(ui, channel, Feedback::Unavailable).await;
            }
            return ui.error(err);
        }
        self.send_looks(ui, channel, true).await
    }

    pub(super) async fn delete_look(
        &mut self,
        ui: &Interface,
        channel: Option<&mut Channel>,
        index: usize,
        origin: LookOrigin,
    ) -> Result<()> {
        if let Err(err) = self.looks.delete_look_async(&self.snapshot.id, index).await {
            if origin == LookOrigin::Guest
                && let Some(channel) = channel
            {
                return Self::reply(ui, channel, Feedback::Unavailable).await;
            }
            return ui.error(err);
        }
        self.send_looks(ui, channel, true).await
    }

    pub(super) fn queue_target_map(&mut self, target: &BTreeMap<String, ParamValue>) -> bool {
        let names = self.controllable_params();
        let allowed: HashSet<&str> = names.iter().map(String::as_str).collect();
        self.preset_queue.clear();
        for (name, &val) in target {
            if !allowed.contains(name.as_str()) {
                continue;
            }
            let current = self.snapshot.params.get(name).copied().or_else(|| {
                self.snapshot
                    .toggles
                    .get(name)
                    .copied()
                    .map(ParamValue::Bool)
            });
            if current.is_some_and(|cur| cur.matches_type(val) && !cur.approx_eq(val)) {
                self.preset_queue.push_back((name.clone(), val));
            }
        }
        if !self.preset_queue.is_empty() {
            self.preset_due = Instant::now();
            true
        } else {
            false
        }
    }

    pub(super) async fn apply_look(
        &mut self,
        ui: &Interface,
        channel: Option<&mut Channel>,
        index: usize,
        origin: LookOrigin,
    ) -> Result<()> {
        let Some(look) = self.looks.get(&self.snapshot.id, index).cloned() else {
            if origin == LookOrigin::Guest
                && let Some(channel) = channel
            {
                return Self::reply(ui, channel, Feedback::Unavailable).await;
            }
            return Ok(());
        };
        let queued = self.queue_target_map(&look.values);
        let status = if queued {
            Feedback::Updated
        } else {
            Feedback::Unchanged
        };
        if origin == LookOrigin::Guest
            && let Some(channel) = channel
        {
            Self::reply(ui, channel, status).await?;
        } else {
            ui.emit(Event::Feedback { result: status })?;
        }
        Ok(())
    }

    pub(super) async fn restore_baseline(
        &mut self,
        ui: &Interface,
        channel: Option<&mut Channel>,
        origin: LookOrigin,
    ) -> Result<()> {
        let target = self.baseline.clone();
        let queued = self.queue_target_map(&target);
        let status = if queued {
            Feedback::Updated
        } else {
            Feedback::Unchanged
        };
        if origin == LookOrigin::Guest
            && let Some(channel) = channel
        {
            Self::reply(ui, channel, status).await?;
        } else {
            ui.emit(Event::Feedback { result: status })?;
        }
        Ok(())
    }

    pub(super) async fn flush_preset_step(&mut self, ui: &Interface) -> Result<()> {
        if matches!(self.pending, Some(Pending::Avatar(..))) {
            self.preset_queue.clear();
            return Ok(());
        }
        let Some((name, value)) = self.preset_queue.pop_front() else {
            return Ok(());
        };
        if let Err(err) = self.device.check(&self.snapshot.id).await {
            if err == osc::CHANGED {
                self.preset_queue.clear();
                self.refresh = Instant::now();
                return Ok(());
            }
            return Err(err.into());
        }
        ui.permission.apply(|| {
            if self.snapshot.params.contains_key(&name) {
                self.device.set_param(&self.snapshot, &name, value)
            } else if let ParamValue::Bool(enabled) = value {
                self.device.set(&self.snapshot, &name, enabled)
            } else {
                Ok(())
            }
        })?;
        self.preset_due = Instant::now() + INPUT_GAP;
        self.refresh = self
            .refresh
            .min(Instant::now() + std::time::Duration::from_millis(120));
        Ok(())
    }

    pub(super) async fn handle_look_or_sync(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        action: Action,
    ) -> Result<Option<Action>> {
        match action {
            Action::SaveLook { name, revision } if revision == self.revision => {
                self.save_look(ui, Some(channel), &name, LookOrigin::Owner)
                    .await?;
                Ok(None)
            }
            Action::ApplyLook { slot, revision } if revision == self.revision => {
                self.apply_look(ui, Some(channel), usize::from(slot), LookOrigin::Owner)
                    .await?;
                Ok(None)
            }
            Action::DeleteLook { slot, revision } if revision == self.revision => {
                self.delete_look(ui, Some(channel), usize::from(slot), LookOrigin::Owner)
                    .await?;
                Ok(None)
            }
            Action::RestoreLook { revision } if revision == self.revision => {
                self.restore_baseline(ui, Some(channel), LookOrigin::Owner)
                    .await?;
                Ok(None)
            }
            Action::PushHome { link, name } => {
                Packet::HomeShare { link, name }.send(channel).await?;
                Ok(None)
            }
            Action::PushRoom { link, name } => {
                Packet::RoomShare { link, name }.send(channel).await?;
                Ok(None)
            }
            Action::SaveLook { .. }
            | Action::ApplyLook { .. }
            | Action::DeleteLook { .. }
            | Action::RestoreLook { .. } => {
                ui.error(osc::CHANGED)?;
                Ok(None)
            }
            other => Ok(Some(other)),
        }
    }

    pub(super) fn handle_remote_home(&self, ui: &Interface, link: Launch, name: String) {
        let allowed = ui
            .link_id
            .as_deref()
            .and_then(|id| ui.store.get(id).ok().flatten())
            .is_some_and(|saved| saved.sync_home);
        if allowed {
            let _ = ui.companion.try_send(CompanionSignal::HomeSync {
                from_label: ui.label.clone(),
                link,
                name,
            });
        }
    }

    pub(super) fn handle_remote_room(&self, ui: &Interface, link: Launch) {
        let allowed = ui
            .link_id
            .as_deref()
            .and_then(|id| ui.store.get(id).ok().flatten())
            .is_some_and(|saved| saved.follow_friend);
        if allowed {
            let _ = ui.companion.try_send(CompanionSignal::RoomFollow {
                from_label: ui.label.clone(),
                link,
            });
        }
    }
}
