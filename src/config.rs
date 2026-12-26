use crate::links::{Launch, UserId};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub const MAX_CONFIG: usize = 64 * 1024;
pub const MAX_PARTY: usize = 24;

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Friend {
    pub id: UserId,
    pub name: String,
    #[serde(default = "yes")]
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Home {
    pub link: Launch,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Settings {
    pub party_enabled: bool,
    pub home_enabled: bool,
    pub avatars_enabled: bool,
    pub friends: Vec<Friend>,
    pub home: Option<Home>,
    pub open_invites: bool,
    pub redirect_home: bool,
    pub show_on_launch: bool,
    pub auto_updates: bool,
    pub pending_steam_user: Option<u32>,
    pub settle_delay_ms: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            party_enabled: true,
            home_enabled: true,
            avatars_enabled: true,
            friends: Vec::new(),
            home: None,
            open_invites: false,
            redirect_home: false,
            show_on_launch: true,
            auto_updates: true,
            pending_steam_user: None,
            settle_delay_ms: 1200,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct StoredSettings {
    party_enabled: bool,
    home_enabled: bool,
    avatars_enabled: bool,
    friend: Option<Friend>,
    friends: Vec<Friend>,
    home: Option<Home>,
    open_invites: bool,
    redirect_home: bool,
    show_on_launch: bool,
    auto_updates: bool,
    pending_steam_user: Option<u32>,
    settle_delay_ms: u64,
}

impl Default for StoredSettings {
    fn default() -> Self {
        let base = Settings::default();
        Self {
            party_enabled: base.party_enabled,
            home_enabled: base.home_enabled,
            avatars_enabled: base.avatars_enabled,
            friend: None,
            friends: base.friends,
            home: base.home,
            open_invites: base.open_invites,
            redirect_home: base.redirect_home,
            show_on_launch: base.show_on_launch,
            auto_updates: base.auto_updates,
            pending_steam_user: base.pending_steam_user,
            settle_delay_ms: base.settle_delay_ms,
        }
    }
}

pub fn is_unsafe_text_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

pub(crate) fn sanitize_text(input: &str, max_chars: usize) -> String {
    input
        .trim()
        .chars()
        .filter(|c| !is_unsafe_text_char(*c))
        .take(max_chars)
        .collect()
}

fn label(input: &str) -> Result<String, &'static str> {
    let value = input.trim();
    if value.chars().count() > 80 || value.chars().any(is_unsafe_text_char) {
        return Err("Use a name up to 80 characters long.");
    }
    Ok(value.to_owned())
}

impl Settings {
    pub fn active_friends(&self) -> impl Iterator<Item = &Friend> {
        self.friends
            .iter()
            .filter(|f| self.party_enabled && f.active)
    }

    pub fn has_active_friends(&self) -> bool {
        self.active_friends().next().is_some()
    }

    pub fn is_active_friend(&self, id: &UserId) -> bool {
        self.active_friends().any(|f| f.id == *id)
    }

    pub fn add_friend(&mut self, value: &str, name: &str) -> Result<(), &'static str> {
        let id = UserId::parse(value)?;
        let name = label(name)?;
        if let Some(existing) = self.friends.iter_mut().find(|f| f.id == id) {
            if !name.is_empty() {
                existing.name = name;
            }
            existing.active = true;
            return Ok(());
        }
        if self.friends.len() >= MAX_PARTY {
            return Err("You can save up to 24 friends.");
        }
        self.friends.push(Friend {
            id,
            name,
            active: true,
        });
        Ok(())
    }

    pub fn update_friend(
        &mut self,
        current: &UserId,
        value: &str,
        name: &str,
    ) -> Result<(), &'static str> {
        let id = UserId::parse(value)?;
        let name = label(name)?;
        let index = self
            .friends
            .iter()
            .position(|f| f.id == *current)
            .ok_or("Choose a friend first.")?;
        if id != *current && self.friends.iter().any(|f| f.id == id) {
            return Err("This friend is already in your party.");
        }
        if id != *current && self.friends.len() == 1 {
            self.open_invites = false;
        }
        self.friends[index].id = id;
        self.friends[index].name = name;
        Ok(())
    }

    pub fn set_friend_active(&mut self, id: &UserId, active: bool) -> Result<(), &'static str> {
        let friend = self
            .friends
            .iter_mut()
            .find(|f| f.id == *id)
            .ok_or("Choose a friend first.")?;
        friend.active = active;
        Ok(())
    }

    pub fn remove_friend(&mut self, id: &UserId) -> Result<(), &'static str> {
        let index = self
            .friends
            .iter()
            .position(|f| f.id == *id)
            .ok_or("Choose a friend first.")?;
        self.friends.remove(index);
        if self.friends.is_empty() {
            self.open_invites = false;
        }
        Ok(())
    }

    pub fn set_home(&mut self, value: &str, name: &str) -> Result<(), &'static str> {
        let link = Launch::parse(value)?;
        let name = label(name)?;
        if self.home.as_ref().is_none_or(|h| h.link != link) {
            self.pending_steam_user = None;
        }
        self.home = Some(Home { link, name });
        Ok(())
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.friends.len() > MAX_PARTY {
            return Err("You can save up to 24 friends.");
        }
        let mut seen = BTreeSet::new();
        for f in &self.friends {
            label(&f.name)?;
            if !seen.insert(&f.id) {
                return Err("Check the party list in settings.");
            }
        }
        if let Some(h) = &self.home {
            label(&h.name)?;
        }
        if self.open_invites && self.friends.is_empty() {
            return Err("Add a friend first.");
        }
        if (self.redirect_home || self.pending_steam_user.is_some()) && self.home.is_none() {
            return Err("Choose a home instance first.");
        }
        if !(1..=60_000).contains(&self.settle_delay_ms) || self.pending_steam_user == Some(0) {
            return Err("Check the delay and Steam account in settings.");
        }
        Ok(())
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let text = read_bounded(path, MAX_CONFIG)?;
        let mut stored: StoredSettings = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if stored.friend.is_some() && !stored.friends.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Settings cannot specify both friend and friends.",
            ));
        }
        if let Some(friend) = stored.friend.take() {
            stored.friends.push(friend);
        }
        let settings = Self {
            party_enabled: stored.party_enabled,
            home_enabled: stored.home_enabled,
            avatars_enabled: stored.avatars_enabled,
            friends: stored.friends,
            home: stored.home,
            open_invites: stored.open_invites,
            redirect_home: stored.redirect_home,
            show_on_launch: stored.show_on_launch,
            auto_updates: stored.auto_updates,
            pending_steam_user: stored.pending_steam_user,
            settle_delay_ms: stored.settle_delay_ms,
        };
        settings
            .validate()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(settings)
    }

    pub fn repair(&self, path: &Path) -> io::Result<()> {
        self.validate().map_err(io::Error::other)?;
        match Self::load(path) {
            Err(e)
                if e.kind() == io::ErrorKind::InvalidData && path.symlink_metadata()?.is_file() => {
            }
            Err(e) => return Err(e),
            Ok(_) => return Err(io::Error::other("Settings are readable again.")),
        }
        let backup = path.with_file_name(format!("settings.invalid-{}.json", uuid::Uuid::new_v4()));
        fs::rename(path, &backup)?;
        if let Err(e) = self.save(path) {
            if !path.try_exists()? {
                fs::rename(backup, path)?;
            }
            return Err(e);
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        atomic_write(path, &bytes)
    }

    pub fn import(&self, text: &str) -> Result<Self, &'static str> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Previous {
            target_user_id: Option<String>,
            target_display_name: Option<String>,
            auto_open_invite_from_user_id: Option<String>,
            launch_url: Option<String>,
            home_world_name: Option<String>,
            show_on_vr_chat_launch: Option<bool>,
        }
        if text.len() > MAX_CONFIG {
            return Err("That file is too large to import.");
        }
        let old: Previous = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|_| "That file isn’t a VRC Together settings file.")?;
        let mut next = self.clone();
        let mut changed = false;
        fn non_empty(v: Option<&str>) -> Option<&str> {
            v.map(str::trim).filter(|s| !s.is_empty())
        }
        let auto = non_empty(old.auto_open_invite_from_user_id.as_deref());
        let target = non_empty(old.target_user_id.as_deref());
        if let Some(friend) = auto.or(target) {
            let name = if target == Some(friend) {
                old.target_display_name.as_deref().unwrap_or("")
            } else {
                ""
            };
            next.add_friend(friend, name)?;
            if auto.is_some() {
                next.open_invites = true;
            }
            changed = true;
        }
        if let Some(launch) = non_empty(old.launch_url.as_deref()) {
            next.set_home(launch, old.home_world_name.as_deref().unwrap_or(""))?;
            next.redirect_home = true;
            changed = true;
        }
        if let Some(show) = old.show_on_vr_chat_launch {
            next.show_on_launch = show;
            changed = true;
        }
        if !changed {
            return Err("No friend or home settings were found in that file.");
        }
        next.validate()?;
        Ok(next)
    }
}

pub fn read_bounded(path: &Path, limit: usize) -> io::Result<String> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path is not a regular file",
        ));
    }
    let mut data = Vec::new();
    let read = fs::File::open(path)?
        .take(limit.saturating_add(1) as u64)
        .read_to_end(&mut data)?;
    if read > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file too large"));
    }
    String::from_utf8(data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map(|_| ()).map_err(|e| e.error)
}
