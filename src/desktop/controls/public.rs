use super::super::job::Job;
use super::{
    catalog::Account,
    protocol::{Feedback, Interface, PublicAccess, PublicItem, Result},
    remember::PUBLIC_LIMIT,
};
use std::{
    collections::HashSet,
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::time::{Instant, timeout};
use vrctogether::{
    api::{Avatar, Failure, Library, MAX_AVATARS},
    links::AvatarId,
};

pub(super) const BAD_LINK: &str = "Paste a VRChat avatar link or ID.";
const SIGN_IN: &str = "Sign in to the same VRChat account to use public avatars.";
const STORAGE: &str = "Couldn’t open the public avatar list on this PC.";
const LOOKUP: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Work {
    Owner,
    Friend,
    Wear,
    WearFavorite,
}

pub(super) enum Edit {
    Add(Avatar),
    Remove(AvatarId),
}

type Checked = std::result::Result<Avatar, Feedback>;

pub(super) struct Roster {
    pub access: PublicAccess,
    account: Option<Account>,
    items: Vec<Avatar>,
    disk_stamp: Option<(SystemTime, u64)>,
    locked: bool,
    next_friend: Instant,
    task: Job<(Work, Checked)>,
}

fn stat_file(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

pub(super) fn failure(error: Failure) -> Feedback {
    match error {
        Failure::Forbidden | Failure::Http(404) => Feedback::NotPublic,
        Failure::RateLimited(_) => Feedback::Limited,
        _ => Feedback::Unavailable,
    }
}

pub(super) fn message(error: Feedback) -> &'static str {
    match error {
        Feedback::NotPublic => "VRChat couldn’t find a public avatar at that link.",
        Feedback::AlreadyListed => "That avatar is already on the list.",
        Feedback::ListFull => "The list is full. Remove a public avatar first.",
        Feedback::Limited => "VRChat is busy. Try again later.",
        Feedback::Wait => "Wait for the current change to finish.",
        Feedback::Denied => SIGN_IN,
        _ => "Couldn’t check the avatar. Check your VRChat sign-in and try again.",
    }
}

impl Roster {
    pub async fn open(ui: &Interface, account: Option<&Account>) -> Self {
        let account = account.filter(|(_, id)| Some(id) == ui.user.as_ref());
        let (saved, disk_stamp) = if let Some((_, user)) = account {
            let path = ui.store.public_path(user);
            (ui.store.public_list(user).await, stat_file(&path))
        } else {
            (Ok(Vec::new()), None)
        };
        Self {
            access: PublicAccess::default(),
            locked: saved.is_err(),
            items: saved.unwrap_or_default(),
            disk_stamp,
            account: account.cloned(),
            next_friend: Instant::now(),
            task: Job::default(),
        }
    }

    pub async fn reload_if_changed(&mut self, ui: &Interface) -> Result<bool> {
        let Some((_, user)) = &self.account else {
            return Ok(false);
        };
        let path = ui.store.public_path(user);
        let next_stamp = stat_file(&path);
        if next_stamp == self.disk_stamp {
            return Ok(false);
        }
        let Ok(next_items) = ui.store.public_list(user).await else {
            return Ok(false);
        };
        self.disk_stamp = next_stamp;
        self.locked = false;
        if next_items == self.items {
            return Ok(false);
        }
        self.items = next_items;
        Ok(true)
    }

    pub fn items(&self) -> Vec<PublicItem> {
        self.items
            .iter()
            .map(|a| PublicItem {
                id: a.id.clone(),
                name: a.name.clone(),
            })
            .collect()
    }

    pub fn enabled(&self) -> bool {
        self.access.share && self.account.is_some() && !self.locked
    }

    pub fn can_add(&self) -> bool {
        self.enabled() && self.access.add
    }

    pub fn check_storage(&self) -> Result<()> {
        if self.locked {
            return Err(STORAGE.into());
        }
        Ok(())
    }

    pub fn has_controls(&self, access: PublicAccess) -> bool {
        access.share
            && self.account.is_some()
            && !self.locked
            && (access.add || !self.items.is_empty())
    }

    pub fn validate(&self, next: PublicAccess) -> Result<()> {
        if next.add && !next.share {
            return Err(SIGN_IN.into());
        }
        if (!next.share || self.access.share) && (!next.add || self.access.add) {
            if next.share
                && !next.add
                && self.access.add
                && self.account.is_some()
                && !self.locked
                && self.items.is_empty()
            {
                return Err("Add a public avatar or allow your friend to add one.".into());
            }
            return Ok(());
        }
        self.check_storage()?;
        if self.account.is_none() {
            return Err(SIGN_IN.into());
        }
        if !next.add && self.items.is_empty() {
            return Err("Add a public avatar or allow your friend to add one.".into());
        }
        Ok(())
    }

    pub fn merge(&self, library: &mut Option<Arc<Library>>) -> Result<()> {
        if let Some(current) = library {
            Arc::make_mut(current).avatars.retain(|a| !a.public);
        }
        if self.enabled() && !self.items.is_empty() {
            if library.is_none() {
                let api = self.account.as_ref().map(|(api, _)| api.clone());
                *library = Some(Arc::new(
                    Library::from_avatars(vec![], api).map_err(Failure::message)?,
                ));
            }
            if let Some(lib) = library {
                let avatars = &mut Arc::make_mut(lib).avatars;
                let owned: HashSet<_> = avatars.iter().map(|a| &a.id).collect();
                let extra: Vec<_> = self
                    .items
                    .iter()
                    .filter(|a| !owned.contains(&a.id))
                    .collect();
                avatars.extend(extra.into_iter().cloned());
                if avatars.len() > MAX_AVATARS {
                    return Err(message(Feedback::ListFull).into());
                }
            }
        }
        if library.as_ref().is_some_and(|lib| lib.avatars.is_empty()) {
            *library = None;
        }
        Ok(())
    }

    pub fn busy(&self) -> bool {
        self.task.busy()
    }

    pub fn cancel(&mut self) {
        self.task.cancel();
    }

    pub fn start(
        &mut self,
        work: Work,
        id: AvatarId,
        current: &AvatarId,
    ) -> std::result::Result<(), Feedback> {
        let (api, user) = self.account.clone().ok_or(Feedback::Denied)?;
        let is_wear = matches!(work, Work::Wear | Work::WearFavorite);
        if (self.locked && work != Work::WearFavorite)
            || (work == Work::Friend && !self.can_add())
            || (work == Work::Wear && !self.enabled())
        {
            return Err(Feedback::Denied);
        }
        if self.busy() || (work == Work::Friend && self.next_friend > Instant::now()) {
            return Err(Feedback::Wait);
        }
        if !is_wear {
            if self.items.iter().any(|item| item.id == id) {
                return Err(Feedback::AlreadyListed);
            }
            if self.items.len() >= PUBLIC_LIMIT {
                return Err(Feedback::ListFull);
            }
        }
        if work == Work::Friend {
            self.next_friend = Instant::now() + Duration::from_secs(2);
        }
        let current = current.clone();
        self.task.start(async move {
            let lookup = async {
                let avatar = api.public_avatar(&id).await.map_err(failure)?;
                if is_wear {
                    api.verify_wearing(&user, &current).await.map_err(|error| {
                        if error == Failure::Forbidden {
                            Feedback::Unavailable
                        } else {
                            failure(error)
                        }
                    })?;
                }
                Ok(avatar)
            };
            (
                work,
                timeout(LOOKUP, lookup)
                    .await
                    .unwrap_or(Err(Feedback::Unavailable)),
            )
        });
        Ok(())
    }

    pub async fn finish(&mut self) -> Result<(Work, Checked)> {
        self.task.finish().await.map_err(String::from)
    }

    pub async fn select(
        &self,
        ui: &Interface,
        avatar: &Avatar,
    ) -> std::result::Result<(), Feedback> {
        let (api, user) = self.account.as_ref().ok_or(Feedback::Denied)?;
        if !self.enabled() || !avatar.public || !self.items.iter().any(|a| a.id == avatar.id) {
            return Err(Feedback::Denied);
        }
        ui.permission
            .apply(|| Ok(()))
            .map_err(|_| Feedback::Denied)?;
        timeout(Duration::from_secs(6), api.select_public(user, &avatar.id))
            .await
            .map_err(|_| Feedback::Unavailable)?
            .map_err(failure)
    }

    pub async fn select_favorite(
        &self,
        ui: &Interface,
        id: &AvatarId,
    ) -> std::result::Result<(), Feedback> {
        let (api, user) = self.account.as_ref().ok_or(Feedback::Denied)?;
        ui.permission
            .apply(|| Ok(()))
            .map_err(|_| Feedback::Denied)?;
        timeout(Duration::from_secs(6), api.select_public(user, id))
            .await
            .map_err(|_| Feedback::Unavailable)?
            .map_err(failure)
    }

    pub async fn edit(&mut self, ui: &Interface, change: Edit) -> Result<()> {
        let (_, user) = self.account.as_ref().ok_or(SIGN_IN)?;
        self.check_storage()?;
        let mut items = self.items.clone();
        match change {
            Edit::Add(avatar) => items.push(avatar),
            Edit::Remove(id) => {
                items.retain(|item| item.id != id);
                if items.len() == self.items.len() {
                    return Err("That avatar is no longer on your list.".into());
                }
            }
        }
        self.items = ui.store.save_public(user, items, &ui.permission).await?;
        self.disk_stamp = stat_file(&ui.store.public_path(user));
        Ok(())
    }
}
