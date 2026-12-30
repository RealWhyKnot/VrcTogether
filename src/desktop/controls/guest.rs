use super::{
    protocol::{
        self, CONFIRM_LIMIT, Change, CompanionSignal, DURATION, Event, Feedback, INVALID,
        Interface, Menu, Packet, Request, Result,
    },
    remember::Link,
    transport::{Channel, Invite, TIMEOUT},
};
use std::time::Duration;
use tokio::time::{Instant, sleep_until};
use vrctogether::osc::ParamValue;
use zeroize::Zeroizing;

const DECLINED: &str = "Your friend didn’t approve in time.";

pub(super) async fn run(
    relay: &str,
    code: Zeroizing<String>,
    remember: bool,
    label: String,
    ui: &mut Interface,
) -> Result<()> {
    let channel = Invite::join(relay, &code, remember).await?;
    drop(code);
    ui.label = label;
    ui.emit(Event::Confirm {
        number: channel.number.clone(),
        owner: false,
        remember,
    })?;
    listen(channel, ui, false).await
}

pub(super) async fn resume(relay: &str, secret: [u8; 32], ui: &mut Interface) -> Result<()> {
    let channel = Invite::resume(relay, secret, false).await?;
    listen(channel, ui, true).await
}

struct PendingChange {
    since: Instant,
    expects_looks: bool,
    pressed: Option<u16>,
    release: Option<Request>,
}

impl PendingChange {
    fn new(request: &Request) -> Self {
        let pressed = match request.change {
            Change::SetParam(ParamValue::Bool(true)) => Some(request.slot),
            Change::SetParam(ParamValue::Int(value)) if value != 0 => Some(request.slot),
            _ => None,
        };
        Self {
            since: Instant::now(),
            expects_looks: matches!(request.change, Change::SaveLook(_) | Change::DeleteLook),
            pressed,
            release: None,
        }
    }

    fn queue_release(&mut self, request: Request) {
        if self.pressed == Some(request.slot)
            && matches!(
                request.change,
                Change::SetParam(ParamValue::Bool(false) | ParamValue::Int(0))
            )
        {
            self.release = Some(request);
        }
    }
}

async fn listen(mut channel: Channel, ui: &mut Interface, mut saved: bool) -> Result<()> {
    let mut heartbeat = protocol::heartbeat();
    let mut session = None;
    let mut revision = 0u32;
    let mut deadline = Instant::now() + CONFIRM_LIMIT;
    let mut pending: Option<PendingChange> = None;
    let mut image = None;
    let mut icon = None;
    loop {
        tokio::select! {
            () = sleep_until(deadline) => {
                return Err(if session.is_some() { TIMEOUT } else { DECLINED }.into());
            }
            _ = heartbeat.tick() => {
                if pending.as_ref().is_some_and(|change| change.since.elapsed() > Duration::from_secs(40)) {
                    return Err("VRChat didn’t confirm the change. Reconnect to try again.".into());
                }
                channel.send(&[0]).await?;
            }
            message = channel.message() => {
                let Some(bytes) = message? else { continue };
                let packet: Packet = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
                match packet {
                    Packet::Remember { secret } if session.is_none() && channel.can_remember && !saved && secret != [0; 32] => {
                        let stored = ui
                            .store
                            .upsert(Link::new(ui.label.clone(), secret, None), &ui.permission)
                            .await?;
                        ui.link_id = Some(stored.id.clone());
                        saved = true;
                        ui.emit(Event::Remembered {
                            id: stored.id.clone(),
                        })?;
                    }
                    Packet::Access { grant, menu } if menu.valid() && (saved || menu.has_controls()) => {
                        if session.is_none() {
                            deadline = Instant::now() + DURATION;
                        }
                        pending = None;
                        image = None;
                        icon = None;
                        revision += 1;
                        ui.emit(Event::Control { menu: menu.clone(), revision })?;
                        session = Some((menu, grant));
                    }
                    Packet::Selection { grant, toggles, current, expression_menu } => {
                        let (menu, key) = session.as_mut().ok_or(INVALID)?;
                        menu.toggles = toggles;
                        menu.current = current;
                        menu.expression_menu = expression_menu;
                        if (menu.avatars.is_empty() && !menu.can_add) || !menu.valid_selection() {
                            return Err(INVALID.into());
                        }
                        *key = grant;
                        pending = None;
                        image = None;
                        icon = None;
                        revision += 1;
                        ui.emit(Event::Selection {
                            toggles: menu.toggles.clone(),
                            current,
                            expression_menu: menu.expression_menu.clone(),
                            revision,
                        })?;
                    }
                    Packet::Values { values } if session.as_ref().is_some_and(|(menu, _): &(Menu, _)| values.len() == menu.toggles.len()) => {
                        ui.emit(Event::Values { values })?;
                    }
                    Packet::ParamValues { values }
                        if session.as_ref().is_some_and(|(menu, _): &(Menu, _)| {
                            menu.expression_menu.as_ref().is_some_and(|m| {
                                values.len() == m.params.len()
                                    && values
                                        .iter()
                                        .zip(&m.params)
                                        .all(|(v, p)| v.is_valid() && v.matches_type(p.value))
                            })
                        }) =>
                    {
                        ui.emit(Event::ParamValues { values })?;
                    }
                    Packet::Looks { looks, can_restore } if session.is_some() => {
                        if pending.as_ref().is_some_and(|change| change.expects_looks) {
                            pending = None;
                        }
                        ui.emit(Event::Looks {
                            looks,
                            can_restore,
                            revision,
                        })?;
                    }
                    Packet::Height { height } if session.is_some() && height.valid() => {
                        if let Some((menu, _)) = session.as_mut() {
                            menu.height = Some(height);
                        }
                        ui.emit(Event::Height { height })?;
                    }
                    Packet::Camera { camera } if session.is_some() && camera.valid() => {
                        if let Some((menu, _)) = session.as_mut() {
                            menu.camera = Some(camera.clone());
                        }
                        ui.emit(Event::Camera { camera })?;
                    }
                    Packet::HomeShare { link, name } if session.is_some() => {
                        let allowed = ui
                            .link_id
                            .as_deref()
                            .and_then(|id| ui.store.get(id).ok().flatten())
                            .is_some_and(|l| l.sync_home);
                        if allowed {
                            let _ = ui.companion.try_send(CompanionSignal::HomeSync {
                                from_label: ui.label.clone(),
                                link,
                                name,
                            });
                        }
                    }
                    Packet::RoomShare { link, .. } if session.is_some() => {
                        let allowed = ui
                            .link_id
                            .as_deref()
                            .and_then(|id| ui.store.get(id).ok().flatten())
                            .is_some_and(|l| l.follow_friend);
                        if allowed {
                            let _ = ui.companion.try_send(CompanionSignal::RoomFollow {
                                from_label: ui.label.clone(),
                                link,
                            });
                        }
                    }
                    Packet::Feedback { result } if session.is_some() => {
                        if !matches!(result, Feedback::Changing) {
                            let release = pending.take().and_then(|change| change.release);
                            if matches!(result, Feedback::Updated | Feedback::Unchanged)
                                && let Some(release) = release
                            {
                                release.send(&mut channel).await?;
                                pending = Some(PendingChange::new(&release));
                            }
                        }
                        ui.emit(Event::Feedback { result })?;
                    }
                    Packet::Image { slot, jpeg } if image == Some(slot) && protocol::valid_preview(&jpeg) => {
                        image = None;
                        ui.emit(Event::Image { slot, jpeg, revision })?;
                    }
                    Packet::MenuIcon { slot, data } if icon == Some(slot) && protocol::valid_icon(&data) => {
                        icon = None;
                        ui.emit(Event::MenuIcon { slot, data, revision })?;
                    }
                    _ => return Err(INVALID.into()),
                }
            }
            action = ui.actions.recv() => {
                let action = action.ok_or(INVALID)?;
                let Some((menu, grant)) = session.as_ref() else { continue };
                let request = match protocol::command(action, menu, revision, *grant) {
                    Ok(Some(request)) => request,
                    Ok(None) => continue,
                    Err(message) => {
                        ui.error(message)?;
                        continue;
                    }
                };
                match &request.change {
                    Change::Preview if image.is_some() => continue,
                    Change::Preview => image = Some(request.slot),
                    Change::MenuIcon if icon.is_some() => continue,
                    Change::MenuIcon => icon = Some(request.slot),
                    Change::SetParam(ParamValue::Float(_))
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
                    | Change::PlayDollyDelayed(_) => {}
                    _ => {
                        if let Some(change) = pending.as_mut() {
                            change.queue_release(request);
                            continue;
                        }
                        pending = Some(PendingChange::new(&request));
                    }
                }
                request.send(&mut channel).await?;
            }
        }
    }
}
