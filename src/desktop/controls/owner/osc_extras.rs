use super::{Channel, Event, Feedback, Interface, OscAccess, Packet, Result, Sharing};
use std::{collections::BTreeMap, time::Duration};
use tokio::time::Instant;
use vrctogether::osc::{
    CameraAction, CameraSlider, CameraState, CameraToggle, ChatboxMessage, Device, HeightState,
    InputAxis, InputButton, MAX_EYE_HEIGHT, MIN_EYE_HEIGHT,
};

const INPUT_DEADMAN: Duration = Duration::from_secs(2);
const TYPING_DEADMAN: Duration = Duration::from_secs(12);
const CHATBOX_GAP: Duration = Duration::from_millis(900);

pub(super) struct OscRuntime {
    active_axes: BTreeMap<InputAxis, Instant>,
    active_buttons: BTreeMap<InputButton, Instant>,
    typing_until: Option<Instant>,
    next_chatbox: Instant,
    pub last_height: Option<HeightState>,
    pub last_camera: Option<CameraState>,
}

impl OscRuntime {
    pub fn new(now: Instant) -> Self {
        Self {
            active_axes: BTreeMap::new(),
            active_buttons: BTreeMap::new(),
            typing_until: None,
            next_chatbox: now,
            last_height: None,
            last_camera: None,
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.active_axes
            .values()
            .chain(self.active_buttons.values())
            .chain(self.typing_until.iter())
            .copied()
            .min()
    }

    pub fn release_expired(&mut self, device: &Device, now: Instant) {
        let expired_axes: Vec<InputAxis> = self
            .active_axes
            .iter()
            .filter_map(|(&axis, &due)| (due <= now).then_some(axis))
            .collect();
        for axis in expired_axes {
            self.active_axes.remove(&axis);
            let _ = device.set_input_axis(axis, 0.0);
        }
        let expired_buttons: Vec<InputButton> = self
            .active_buttons
            .iter()
            .filter_map(|(&button, &due)| (due <= now).then_some(button))
            .collect();
        for button in expired_buttons {
            self.active_buttons.remove(&button);
            let _ = device.set_input_button(button, false);
        }
        if self.typing_until.is_some_and(|due| due <= now) {
            self.typing_until = None;
            let _ = device.set_chatbox_typing(false);
        }
    }

    pub fn release_all(&mut self, device: &Device) {
        for axis in std::mem::take(&mut self.active_axes).into_keys() {
            let _ = device.set_input_axis(axis, 0.0);
        }
        for button in std::mem::take(&mut self.active_buttons).into_keys() {
            let _ = device.set_input_button(button, false);
        }
        if self.typing_until.take().is_some() {
            let _ = device.set_chatbox_typing(false);
        }
    }

    pub fn release_for_revoked(&mut self, device: &Device, osc: OscAccess) {
        if !osc.movement {
            for axis in std::mem::take(&mut self.active_axes).into_keys() {
                let _ = device.set_input_axis(axis, 0.0);
            }
            let revoked: Vec<InputButton> = self
                .active_buttons
                .keys()
                .copied()
                .filter(|b| !b.is_voice())
                .collect();
            for button in revoked {
                self.active_buttons.remove(&button);
                let _ = device.set_input_button(button, false);
            }
        }
        if !osc.voice && self.active_buttons.remove(&InputButton::Voice).is_some() {
            let _ = device.set_input_button(InputButton::Voice, false);
        }
        if !osc.chatbox && self.typing_until.take().is_some() {
            let _ = device.set_chatbox_typing(false);
        }
    }
}

impl Sharing {
    pub(super) fn reconcile_selection(
        &mut self,
        ui: &Interface,
        next: &vrctogether::osc::Snapshot,
        switched: bool,
    ) {
        if self.all_toggles {
            self.selected = next.toggles.keys().cloned().collect();
        } else if self.remembered {
            if let Ok(Some(link)) = ui
                .link_id
                .as_deref()
                .map_or_else(|| ui.store.link(), |id| ui.store.get(id))
                && let Some(access) = link.access.as_ref()
            {
                self.selected = access.selection(next);
            } else if switched {
                self.selected.clear();
            } else {
                self.selected.retain(|name| next.toggles.contains_key(name));
            }
        } else if switched {
            self.selected.clear();
        } else {
            self.selected.retain(|name| next.toggles.contains_key(name));
        }
    }

    pub(super) fn effective_height(&self) -> Option<HeightState> {
        self.osc
            .height
            .then(|| self.snapshot.height.unwrap_or_else(HeightState::fallback))
    }

    pub(super) async fn sync_osc_extras(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
    ) -> Result<()> {
        if self.osc.height {
            let next = self.snapshot.height.unwrap_or_else(HeightState::fallback);
            let changed = self
                .extras
                .last_height
                .as_ref()
                .is_none_or(|prev| !prev.approx_eq(&next));
            if changed {
                self.extras.last_height = Some(next);
                ui.emit(Event::Height { height: next })?;
                Packet::Height { height: next }.send(channel).await?;
            }
        } else {
            self.extras.last_height = None;
        }
        if self.osc.camera {
            if let Some(next) = self.device.camera_snapshot().await {
                let changed = self
                    .extras
                    .last_camera
                    .as_ref()
                    .is_none_or(|prev| !prev.approx_eq(&next));
                if changed {
                    self.extras.last_camera = Some(next.clone());
                    ui.emit(Event::Camera {
                        camera: next.clone(),
                    })?;
                    Packet::Camera { camera: next }.send(channel).await?;
                }
            }
        } else {
            self.extras.last_camera = None;
        }
        Ok(())
    }

    pub(super) async fn handle_set_height(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        meters: f32,
    ) -> Result<()> {
        if !self.osc.height {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        if self.snapshot.height.is_some_and(|h| !h.allowed) {
            return Self::reply(ui, channel, Feedback::Unavailable).await;
        }
        if !meters.is_finite() || !(MIN_EYE_HEIGHT..=MAX_EYE_HEIGHT).contains(&meters) {
            return Self::reply(ui, channel, Feedback::Unavailable).await;
        }
        ui.permission.apply(|| self.device.set_eye_height(meters))?;
        let mut next = self.snapshot.height.unwrap_or_else(HeightState::fallback);
        next.current = meters;
        self.snapshot.height = Some(next);
        self.extras.last_height = Some(next);
        self.refresh = self
            .refresh
            .min(Instant::now() + Duration::from_millis(160));
        ui.emit(Event::Height { height: next })?;
        Packet::Height { height: next }.send(channel).await
    }

    pub(super) async fn handle_chatbox(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        message: ChatboxMessage,
    ) -> Result<()> {
        if !self.osc.chatbox {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        let now = Instant::now();
        if now < self.extras.next_chatbox {
            return Self::reply(ui, channel, Feedback::Wait).await;
        }
        self.extras.next_chatbox = now + CHATBOX_GAP;
        ui.permission.apply(|| self.device.send_chatbox(&message))?;
        if self.extras.typing_until.take().is_some() {
            let _ = self.device.set_chatbox_typing(false);
        }
        Self::reply(ui, channel, Feedback::Updated).await
    }

    pub(super) async fn handle_chatbox_typing(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        typing: bool,
    ) -> Result<()> {
        if !self.osc.chatbox {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        ui.permission
            .apply(|| self.device.set_chatbox_typing(typing))?;
        self.extras.typing_until = typing.then(|| Instant::now() + TYPING_DEADMAN);
        Ok(())
    }

    pub(super) async fn handle_input_axis(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        axis: InputAxis,
        value: f32,
    ) -> Result<()> {
        if !self.osc.movement {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        let clamped = if value.is_finite() {
            value.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        ui.permission
            .apply(|| self.device.set_input_axis(axis, clamped))?;
        if clamped.abs() < 0.001 {
            self.extras.active_axes.remove(&axis);
        } else {
            self.extras
                .active_axes
                .insert(axis, Instant::now() + INPUT_DEADMAN);
        }
        Ok(())
    }

    pub(super) async fn handle_input_button(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        button: InputButton,
        pressed: bool,
    ) -> Result<()> {
        let allowed = if button.is_voice() {
            self.osc.voice
        } else {
            self.osc.movement
        };
        if !allowed {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        ui.permission
            .apply(|| self.device.set_input_button(button, pressed))?;
        if pressed {
            self.extras
                .active_buttons
                .insert(button, Instant::now() + INPUT_DEADMAN);
        } else {
            self.extras.active_buttons.remove(&button);
        }
        Ok(())
    }

    pub(super) async fn handle_camera_mode(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        mode: i32,
    ) -> Result<()> {
        if !self.osc.camera {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        ui.permission.apply(|| self.device.set_camera_mode(mode))?;
        self.refresh = self
            .refresh
            .min(Instant::now() + Duration::from_millis(160));
        Self::reply(ui, channel, Feedback::Updated).await
    }

    pub(super) async fn handle_camera_action(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        action: CameraAction,
    ) -> Result<()> {
        if !self.osc.camera {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        ui.permission
            .apply(|| self.device.trigger_camera_action(action))?;
        self.refresh = self
            .refresh
            .min(Instant::now() + Duration::from_millis(200));
        Self::reply(ui, channel, Feedback::Updated).await
    }

    pub(super) async fn handle_camera_toggle(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        toggle: CameraToggle,
        enabled: bool,
    ) -> Result<()> {
        if !self.osc.camera {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        ui.permission
            .apply(|| self.device.set_camera_toggle(toggle, enabled))?;
        self.refresh = self
            .refresh
            .min(Instant::now() + Duration::from_millis(160));
        Self::reply(ui, channel, Feedback::Updated).await
    }

    pub(super) async fn handle_camera_slider(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        slider: CameraSlider,
        value: f32,
    ) -> Result<()> {
        if !self.osc.camera {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        ui.permission
            .apply(|| self.device.set_camera_slider(slider, value))?;
        self.refresh = self
            .refresh
            .min(Instant::now() + Duration::from_millis(160));
        Ok(())
    }

    pub(super) async fn handle_dolly_play(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        play: bool,
    ) -> Result<()> {
        if !self.osc.camera {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        ui.permission.apply(|| self.device.set_dolly_play(play))?;
        Self::reply(ui, channel, Feedback::Updated).await
    }

    pub(super) async fn handle_dolly_delayed(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        seconds: f32,
    ) -> Result<()> {
        if !self.osc.camera {
            return Self::reply(ui, channel, Feedback::Denied).await;
        }
        ui.permission
            .apply(|| self.device.play_dolly_delayed(seconds))?;
        Self::reply(ui, channel, Feedback::Updated).await
    }
}
