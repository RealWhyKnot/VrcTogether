use super::{
    protocol::{
        self, Action, CONFIRM_LIMIT, Change, DURATION, Event, Feedback, INVALID, Interface, Menu,
        Packet, Result,
    },
    remember::Link,
    transport::{Channel, Invite, TIMEOUT},
};
use std::time::Duration;
use tokio::time::{Instant, sleep_until};
use zeroize::Zeroizing;

const DECLINED: &str = "Your friend didn’t approve in time.";

pub(super) async fn run(
    relay: &str,
    code: Zeroizing<String>,
    remember: bool,
    ui: &mut Interface,
) -> Result<()> {
    let channel = Invite::join(relay, &code, remember).await?;
    drop(code);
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

async fn listen(mut channel: Channel, ui: &mut Interface, mut saved: bool) -> Result<()> {
    let mut heartbeat = protocol::heartbeat();
    let mut session = None;
    let mut revision = 0u32;
    let mut deadline = Instant::now() + CONFIRM_LIMIT;
    let mut pending = None;
    let mut image = None;
    loop {
        tokio::select! {
            () = sleep_until(deadline) => {
                return Err(if session.is_some() { TIMEOUT } else { DECLINED }.into());
            }
            _ = heartbeat.tick() => {
                if pending.is_some_and(|since: Instant| since.elapsed() > Duration::from_secs(40)) {
                    return Err("VRChat didn’t confirm the change. Reconnect to try again.".into());
                }
                channel.send(&[0]).await?;
            }
            message = channel.message() => {
                let Some(bytes) = message? else { continue };
                let packet: Packet = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
                match packet {
                    Packet::Remember { secret } if session.is_none() && channel.can_remember && !saved && secret != [0; 32] => {
                        ui.store.save(Link { secret, access: None }, &ui.permission).await?;
                        saved = true;
                        ui.emit(Event::Remembered)?;
                    }
                    Packet::Access { grant, menu } if menu.valid() && (saved || menu.can_add || !menu.toggles.is_empty() || !menu.avatars.is_empty()) => {
                        if session.is_none() {
                            deadline = Instant::now() + DURATION;
                        }
                        pending = None;
                        image = None;
                        revision += 1;
                        ui.emit(Event::Control { menu: menu.clone(), revision })?;
                        session = Some((menu, grant));
                    }
                    Packet::Selection { grant, toggles, current } => {
                        let (menu, key) = session.as_mut().ok_or(INVALID)?;
                        menu.toggles = toggles;
                        menu.current = current;
                        if (menu.avatars.is_empty() && !menu.can_add) || !menu.valid_selection() {
                            return Err(INVALID.into());
                        }
                        *key = grant;
                        pending = None;
                        image = None;
                        revision += 1;
                        ui.emit(Event::Selection { toggles: menu.toggles.clone(), current, revision })?;
                    }
                    Packet::Values { values } if session.as_ref().is_some_and(|(menu, _): &(Menu, _)| values.len() == menu.toggles.len()) => {
                        ui.emit(Event::Values { values })?;
                    }
                    Packet::Feedback { result } if session.is_some() => {
                        pending = pending.filter(|_| matches!(result, Feedback::Changing)).map(|_| Instant::now());
                        ui.emit(Event::Feedback { result })?;
                    }
                    Packet::Image { slot, jpeg } if image == Some(slot) && protocol::valid_preview(&jpeg) => {
                        image = None;
                        ui.emit(Event::Image { slot, jpeg, revision })?;
                    }
                    _ => return Err(INVALID.into()),
                }
            }
            action = ui.actions.recv() => {
                let action = action.ok_or(INVALID)?;
                let Some((menu, grant)) = &session else { continue };
                if matches!(action, Action::Preview { revision: rev, .. } if rev != revision) {
                    continue;
                }
                let adding = matches!(action, Action::AddPublic { revision: rev, .. } if menu.can_add && rev == revision);
                let Some(request) = protocol::command(action, menu, revision, *grant) else {
                    ui.error(if adding { "Paste a VRChat avatar link or ID." } else { "The list changed. Choose again." })?;
                    continue;
                };
                if matches!(request.change, Change::Preview) {
                    if image.is_some() {
                        continue;
                    }
                    image = Some(request.slot);
                } else {
                    if pending.is_some() {
                        continue;
                    }
                    pending = Some(Instant::now());
                }
                request.send(&mut channel).await?;
            }
        }
    }
}
