use super::{
    Account, Action, CONFIRM_LIMIT, Channel, Endpoint, Event, INVALID, Interface, Invite, Library,
    Link, Packet, Restored, Result, Sharing, Timing, catalog, protocol,
};
use std::sync::Arc;
use tokio::time::{Instant, sleep_until};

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

pub(in super::super) async fn run(
    relay: &str,
    endpoint: Endpoint,
    account: Option<Account>,
    ui: &mut Interface,
) -> Result<()> {
    let mut sharing = Sharing::open(endpoint, ui, account.as_ref(), Timing::DEFAULT).await?;
    sharing.prepare(ui, account.as_ref()).await?;
    sharing.auto_refresh.reset(Instant::now());
    ui.emit(Event::Loading { library: false })?;
    let invite = Invite::create(relay).await?;
    ui.emit(Event::Invite {
        code: invite.code(),
    })?;
    let mut channel = invite.pair(true, false).await?;
    if confirm(ui, &mut channel).await? {
        sharing.device.check(&sharing.snapshot.id).await?;
        let saved = sharing.save(ui, true).await?;
        ui.link_id = Some(saved.id.clone());
        sharing.remembered = true;
        let secret = saved.secret;
        ui.emit(Event::Remembered {
            id: saved.id.clone(),
        })?;
        Packet::Remember { secret }.send(&mut channel).await?;
    }
    sharing.live(ui, channel, account.as_ref()).await
}

pub(in super::super) async fn resume(
    relay: &str,
    endpoint: Endpoint,
    account: Option<Account>,
    agent: Option<String>,
    link: Arc<Link>,
    ui: &mut Interface,
) -> Result<()> {
    resume_with_timing(relay, endpoint, account, agent, link, ui, Timing::DEFAULT).await
}

pub(in super::super) async fn resume_with_timing(
    relay: &str,
    endpoint: Endpoint,
    account: Option<Account>,
    agent: Option<String>,
    link: Arc<Link>,
    ui: &mut Interface,
    timing: Timing,
) -> Result<()> {
    let access = link.access.as_ref().ok_or(INVALID)?;
    link.check(ui.user.as_ref())?;
    let mut channel = Invite::resume(relay, link.secret, true).await?;
    let mut sharing = Sharing::open(endpoint, ui, account.as_ref(), timing).await?;
    sharing.all_toggles = access.all_toggles;
    sharing.owned_enabled = access.allows_owned();
    sharing.osc = access.osc;
    sharing.selected = access.selection(&sharing.snapshot);
    sharing.remembered = true;
    let restored = catalog::restore(
        &link,
        &sharing.snapshot.id,
        account.as_ref(),
        agent,
        ui,
        &mut channel,
    )
    .await?;
    match restored {
        Restored::Fresh(library) => {
            sharing.library = library;
            sharing.auto_refresh.reset(Instant::now());
        }
        Restored::Cached(library) => {
            sharing.library = library;
            sharing.auto_refresh.schedule_soon(Instant::now());
        }
    }
    sharing.public.access = access.public;
    sharing.public.merge(&mut sharing.library)?;
    sharing.live(ui, channel, account.as_ref()).await
}

pub(in super::super) async fn edit(
    endpoint: Endpoint,
    account: Option<Account>,
    link: Arc<Link>,
    ui: &mut Interface,
) -> Result<()> {
    let access = link.access.as_ref().ok_or(INVALID)?;
    link.check(ui.user.as_ref())?;
    let mut sharing = Sharing::open(endpoint, ui, account.as_ref(), Timing::DEFAULT).await?;
    sharing.remembered = true;
    sharing.all_toggles = access.all_toggles;
    sharing.owned_enabled = access.allows_owned();
    sharing.osc = access.osc;
    sharing.selected = access.selection(&sharing.snapshot);
    sharing.public.access = access.public;
    if !access.avatars.is_empty() {
        let library = Library::from_avatars(access.avatars.clone(), None)
            .map_err(vrctogether::api::Failure::message)?;
        sharing.library = Some(Arc::new(library));
    }
    let had_owned = sharing.has_owned_library();
    sharing.prepare(ui, account.as_ref()).await?;
    if had_owned {
        sharing.refresh_owned_for_edit(account.as_ref()).await?;
    }
    sharing.save(ui, false).await?;
    Ok(())
}
