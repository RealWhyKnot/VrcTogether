use super::{
    protocol::{self, Feedback, INVALID, Interface, Packet, Request, Result},
    remember::{Link, WRONG_USER},
    transport::Channel,
};
use std::{sync::Arc, time::Duration};
use tokio::time::timeout;
use vrctogether::{
    api::{Api, Failure, Library, ORIGIN},
    links::{AvatarId, UserId},
};

pub(super) type Account = (Api, UserId);
pub(super) const EMPTY: &str = "No uploaded or purchased avatars found.";
const ACCOUNT: &str = "Sign in to the same account you’re using in VRChat.";

pub(super) async fn load(account: Option<&Account>, current: &AvatarId) -> Result<Library> {
    let (api, id) = account.ok_or(ACCOUNT)?;
    timeout(Duration::from_secs(90), api.library(id, current))
        .await
        .map_err(|_| Failure::Timeout.message())?
        .map_err(|error| match error {
            Failure::Forbidden => ACCOUNT.to_owned(),
            _ => error.message(),
        })
}

pub(super) async fn connected(
    account: Option<&Account>,
    current: &AvatarId,
    channel: &mut Channel,
) -> Result<Library> {
    let request = load(account, current);
    tokio::pin!(request);
    let mut heartbeat = protocol::heartbeat();
    loop {
        tokio::select! {
            result = &mut request => return result,
            _ = heartbeat.tick() => channel.send(&[0]).await?,
            frame = channel.receive() => {
                let bytes = frame?;
                if bytes != [0] {
                    Request::read(&bytes, channel).await?;
                    Packet::Feedback { result: Feedback::Wait }.send(channel).await?;
                }
            }
        }
    }
}

pub(super) async fn restore(
    link: &Link,
    current: &AvatarId,
    account: Option<&Account>,
    agent: Option<String>,
    ui: &Interface,
    channel: &mut Channel,
) -> Result<Option<Arc<Library>>> {
    let access = link.access.as_ref().ok_or(INVALID)?;
    if !access.allows_owned() {
        return Ok(None);
    }
    let library = if let Some((_, user)) = account {
        if user != &access.user {
            return Err(WRONG_USER.into());
        }
        let library = connected(account, current, channel).await?;
        if !access.owned || access.avatars != library.avatars {
            let mut refreshed = link.clone();
            let saved = refreshed.access.as_mut().ok_or(INVALID)?;
            saved.owned = true;
            saved.avatars = library.avatars.clone();
            ui.store.save(refreshed, &ui.permission).await?;
        }
        library
    } else if access.avatars.is_empty() {
        return Ok(None);
    } else {
        let public = agent.and_then(|agent| Api::new(ORIGIN, &agent).ok());
        Library::from_avatars(access.avatars.clone(), public).map_err(Failure::message)?
    };
    Ok((!library.avatars.is_empty()).then(|| Arc::new(library)))
}
