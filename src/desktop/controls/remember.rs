use super::protocol::{OscAccess, PublicAccess, Result, Revocation};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tempfile::NamedTempFile;
use uuid::Uuid;
use vrctogether::{
    api::{Avatar, Library},
    config::{is_unsafe_text_char, sanitize_text},
    links::{AvatarId, UserId},
    osc::{Snapshot, valid_toggle},
    sealed,
};
use zeroize::Zeroize;

const LEGACY_PURPOSE: &[u8] = b"app.vrctogether.desktop/avatar-link/1";
const LINKS_PURPOSE: &[u8] = b"app.vrctogether.desktop/avatar-links/2";
const LIMIT: usize = 8 * 1024 * 1024;
pub(super) const PUBLIC_LIMIT: usize = 256;
pub(super) const MAX_LINKS: usize = 6;
const PUBLIC_ERROR: &str = "Couldn’t read the public avatar list on this PC.";
const UNAVAILABLE: &str = "Can’t read this saved connection. Forget it and pair again.";
const SAVE: &str = "Couldn’t save access on this PC. Check your storage and try again.";
const REMOVE: &str =
    "Couldn’t delete saved access. Try Forget friend again before reopening the app.";
pub(super) const WRONG_USER: &str = "Open VRChat with the account that shared these controls.";

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Access {
    pub user: UserId,
    #[serde(default)]
    pub owned: bool,
    pub avatars: Vec<Avatar>,
    #[serde(default)]
    pub public: PublicAccess,
    #[serde(default)]
    pub all_toggles: bool,
    #[serde(default)]
    pub osc: OscAccess,
    toggles: BTreeMap<AvatarId, Vec<String>>,
}

#[derive(Default)]
pub(super) struct AccessPatch {
    pub all_toggles: Option<bool>,
    pub owned: Option<bool>,
    pub public: Option<PublicAccess>,
    pub osc: Option<OscAccess>,
}

impl Access {
    pub fn new(user: UserId) -> Self {
        Self {
            user,
            owned: false,
            avatars: Vec::new(),
            public: PublicAccess::default(),
            all_toggles: false,
            osc: OscAccess::default(),
            toggles: BTreeMap::new(),
        }
    }

    pub fn allows_owned(&self) -> bool {
        self.owned || !self.avatars.is_empty()
    }

    pub fn update(&mut self, id: &AvatarId, names: &[String], library: Option<&Library>) {
        if self.owned {
            if let Some(lib) = library {
                let cached: Vec<Avatar> =
                    lib.avatars.iter().filter(|a| !a.public).cloned().collect();
                if !cached.is_empty() {
                    self.avatars = cached;
                }
            }
        } else {
            self.avatars.clear();
        }
        if self.all_toggles || names.is_empty() {
            self.toggles.remove(id);
        } else {
            self.toggles.insert(id.clone(), names.to_vec());
        }
    }

    pub fn selection(&self, snapshot: &Snapshot) -> Vec<String> {
        if self.all_toggles {
            return snapshot.toggles.keys().cloned().collect();
        }
        self.toggles
            .get(&snapshot.id)
            .into_iter()
            .flatten()
            .filter(|name| snapshot.toggles.contains_key(*name))
            .cloned()
            .collect()
    }

    pub fn toggle_count(&self) -> usize {
        self.toggles.values().map(Vec::len).sum()
    }

    fn valid(&self) -> bool {
        Library::valid(&self.avatars)
            && self.avatars.iter().all(|a| !a.public)
            && (!self.public.add || self.public.share)
            && self.toggles.values().all(|names| {
                let mut seen = HashSet::new();
                names.len() <= 8192 && names.iter().all(|n| valid_toggle(n) && seen.insert(n))
            })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyLink {
    secret: [u8; 32],
    access: Option<Access>,
}

fn default_id() -> String {
    Uuid::new_v4().to_string()
}

pub(super) fn clean_label(raw: &str, owner: bool) -> String {
    let cleaned = sanitize_text(raw, 40);
    if cleaned.is_empty() {
        if owner {
            "Shared avatar".into()
        } else {
            "Friend’s avatar".into()
        }
    } else {
        cleaned
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Link {
    #[serde(default = "default_id")]
    pub id: String,
    #[serde(default)]
    pub label: String,
    pub secret: [u8; 32],
    pub access: Option<Access>,
    #[serde(default)]
    pub sync_home: bool,
    #[serde(default)]
    pub follow_friend: bool,
    #[serde(default)]
    pub paused: bool,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

impl Link {
    pub fn new(label: String, secret: [u8; 32], access: Option<Access>) -> Self {
        let owner = access.is_some();
        Self {
            id: default_id(),
            label: clean_label(&label, owner),
            secret,
            access,
            sync_home: false,
            follow_friend: false,
            paused: false,
        }
    }

    pub fn is_owner(&self) -> bool {
        self.access.is_some()
    }

    pub fn check(&self, user: Option<&UserId>) -> Result<()> {
        if self
            .access
            .as_ref()
            .is_some_and(|access| Some(&access.user) != user)
        {
            return Err(WRONG_USER.into());
        }
        Ok(())
    }

    fn valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= 64
            && !self.label.chars().any(is_unsafe_text_char)
            && self.label.chars().count() <= 40
            && self.secret != [0; 32]
            && self.access.as_ref().is_none_or(Access::valid)
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredLinks {
    links: Vec<Link>,
}

#[derive(Clone)]
pub(super) struct Store {
    dir: Arc<PathBuf>,
    path: Arc<PathBuf>,
    legacy_path: Arc<PathBuf>,
    write_lock: Arc<Mutex<()>>,
    values: Arc<Mutex<Result<Vec<Arc<Link>>>>>,
}

fn read_all(path: &Path, legacy_path: &Path) -> Result<Vec<Arc<Link>>> {
    if path.with_extension("revoked").try_exists().unwrap_or(true) {
        return Err(REMOVE.into());
    }
    if let Some(stored) = unseal::<StoredLinks>(path, LINKS_PURPOSE)? {
        if stored.links.len() > MAX_LINKS || !stored.links.iter().all(Link::valid) {
            return Err(UNAVAILABLE.into());
        }
        return Ok(stored.links.into_iter().map(Arc::new).collect());
    }
    if legacy_path
        .with_extension("revoked")
        .try_exists()
        .unwrap_or(true)
    {
        return Err(REMOVE.into());
    }
    let Some(legacy) = unseal::<LegacyLink>(legacy_path, LEGACY_PURPOSE)? else {
        return Ok(Vec::new());
    };
    if legacy.secret == [0; 32] || !legacy.access.as_ref().is_none_or(Access::valid) {
        return Err(UNAVAILABLE.into());
    }
    let owner = legacy.access.is_some();
    let migrated = Link {
        id: "primary".into(),
        label: clean_label("", owner),
        secret: legacy.secret,
        access: legacy.access,
        sync_home: false,
        follow_friend: false,
        paused: false,
    };
    Ok(vec![Arc::new(migrated)])
}

fn unseal<Record: DeserializeOwned>(path: &Path, purpose: &[u8]) -> Result<Option<Record>> {
    sealed::unseal(path, purpose, LIMIT).map_err(|_| UNAVAILABLE.into())
}

fn seal(path: &Path, purpose: &[u8], value: &impl Serialize) -> Result<NamedTempFile> {
    sealed::seal(path, purpose, LIMIT, value).map_err(|_| SAVE.into())
}

impl Store {
    pub fn open(dir: &Path) -> Self {
        let path = dir.join("avatar-links.bin");
        let legacy_path = dir.join("avatar-link.bin");
        Self {
            dir: Arc::new(dir.to_path_buf()),
            write_lock: Arc::new(Mutex::new(())),
            values: Arc::new(Mutex::new(read_all(&path, &legacy_path))),
            path: Arc::new(path),
            legacy_path: Arc::new(legacy_path),
        }
    }

    pub fn base_dir(&self) -> &Path {
        &self.dir
    }

    pub fn links(&self) -> Result<Vec<Arc<Link>>> {
        self.values.lock().map_err(|_| UNAVAILABLE)?.clone()
    }

    pub fn get(&self, id: &str) -> Result<Option<Arc<Link>>> {
        Ok(self.links()?.into_iter().find(|link| link.id == id))
    }

    pub fn link(&self) -> Result<Option<Arc<Link>>> {
        Ok(self.links()?.into_iter().next())
    }

    pub fn menus_dir(&self) -> PathBuf {
        self.dir.join("menus")
    }

    pub fn public_path(&self, user: &UserId) -> PathBuf {
        self.public_file(user).0
    }

    fn public_file(&self, user: &UserId) -> (PathBuf, String) {
        let purpose = format!("app.vrctogether.desktop/public-avatars/1/{}", user.as_str());
        let key = URL_SAFE_NO_PAD.encode(Sha256::digest(purpose.as_bytes()));
        (self.dir.join(format!("public-{key}.bin")), purpose)
    }

    pub async fn public_list(&self, user: &UserId) -> Result<Vec<Avatar>> {
        let (path, purpose) = self.public_file(user);
        tokio::task::spawn_blocking(move || {
            let Some(items) = sealed::unseal::<Vec<Avatar>>(&path, purpose.as_bytes(), LIMIT)
                .map_err(|_| PUBLIC_ERROR)?
            else {
                return Ok(Vec::new());
            };
            if items.len() > PUBLIC_LIMIT
                || !Library::valid(&items)
                || !items.iter().all(|a| a.public)
            {
                return Err(PUBLIC_ERROR.into());
            }
            Ok(items)
        })
        .await
        .map_err(|_| PUBLIC_ERROR)?
    }

    pub async fn save_public(
        &self,
        user: &UserId,
        items: Vec<Avatar>,
        permission: &Revocation,
    ) -> Result<Vec<Avatar>> {
        if items.len() > PUBLIC_LIMIT || !Library::valid(&items) || !items.iter().all(|a| a.public)
        {
            return Err(PUBLIC_ERROR.into());
        }
        let (path, purpose) = self.public_file(user);
        if items.is_empty() {
            let rm_path = path.clone();
            let removed = tokio::task::spawn_blocking(move || sealed::remove_or_revoke(&rm_path))
                .await
                .map_err(|_| PUBLIC_ERROR)?;
            if !removed {
                return Err(PUBLIC_ERROR.into());
            }
            return Ok(items);
        }
        let cloned = items.clone();
        let save_path = path.clone();
        let temp = tokio::task::spawn_blocking(move || {
            sealed::seal(&save_path, purpose.as_bytes(), LIMIT, &cloned).map_err(|_| PUBLIC_ERROR)
        })
        .await
        .map_err(|_| PUBLIC_ERROR)??;
        permission.apply(|| {
            temp.persist(&path).map_err(|_| PUBLIC_ERROR)?;
            Ok(())
        })?;
        Ok(items)
    }

    pub async fn upsert(&self, mut link: Link, permission: &Revocation) -> Result<Arc<Link>> {
        link.label = clean_label(&link.label, link.is_owner());
        if !link.valid() {
            return Err(SAVE.into());
        }
        let write_lock = Arc::clone(&self.write_lock);
        let values = Arc::clone(&self.values);
        let path = Arc::clone(&self.path);
        let legacy = Arc::clone(&self.legacy_path);
        let permission = permission.clone();
        tokio::task::spawn_blocking(move || {
            let _write = write_lock.lock().map_err(|_| SAVE)?;
            permission.apply(|| Ok(()))?;
            let existing = values.lock().map_err(|_| SAVE)?.clone()?;
            let mut next: Vec<Link> = existing.into_iter().map(|l| (*l).clone()).collect();
            if let Some(slot) = next.iter_mut().find(|l| l.id == link.id) {
                *slot = link.clone();
            } else {
                if next.len() >= MAX_LINKS {
                    return Err("You can remember up to 6 friends.".into());
                }
                next.push(link.clone());
            }
            let stored = StoredLinks {
                links: next.clone(),
            };
            let temp = seal(&path, LINKS_PURPOSE, &stored)?;
            let saved_arc = Arc::new(link);
            let all_arcs: Vec<Arc<Link>> = next.into_iter().map(Arc::new).collect();
            permission.apply(|| {
                let mut slot = values.lock().map_err(|_| SAVE)?;
                if temp.persist(&*path).is_err() {
                    if path.exists() {
                        let _ = sealed::remove_or_revoke(&path);
                        *slot = Err(REMOVE.into());
                    }
                    return Err(SAVE);
                }
                let _ = std::fs::remove_file(&*legacy);
                let _ = std::fs::remove_file(legacy.with_extension("revoked"));
                *slot = Ok(all_arcs);
                Ok(())
            })?;
            Ok(saved_arc)
        })
        .await
        .map_err(|_| SAVE)?
    }

    pub fn update_meta(
        &self,
        id: &str,
        label: Option<&str>,
        sync_home: Option<bool>,
        follow_friend: Option<bool>,
        paused: Option<bool>,
    ) -> Result<Arc<Link>> {
        let _write = self.write_lock.lock().map_err(|_| SAVE)?;
        let mut slot = self.values.lock().map_err(|_| SAVE)?;
        let current = slot.as_ref().map_err(|_| UNAVAILABLE)?;
        let mut next: Vec<Link> = current.iter().map(|l| (**l).clone()).collect();
        let item = next.iter_mut().find(|l| l.id == id).ok_or(UNAVAILABLE)?;
        if let Some(name) = label {
            item.label = clean_label(name, item.is_owner());
        }
        if let Some(val) = sync_home {
            item.sync_home = val;
        }
        if let Some(val) = follow_friend {
            item.follow_friend = val;
        }
        if let Some(val) = paused {
            item.paused = val;
        }
        let updated = Arc::new(item.clone());
        let stored = StoredLinks {
            links: next.clone(),
        };
        let temp = seal(&self.path, LINKS_PURPOSE, &stored)?;
        temp.persist(&*self.path).map_err(|_| SAVE)?;
        let _ = std::fs::remove_file(&*self.legacy_path);
        *slot = Ok(next.into_iter().map(Arc::new).collect());
        Ok(updated)
    }

    pub fn update_access(
        &self,
        id: &str,
        user: Option<&UserId>,
        patch: AccessPatch,
    ) -> Result<Arc<Link>> {
        let _write = self.write_lock.lock().map_err(|_| SAVE)?;
        let mut slot = self.values.lock().map_err(|_| SAVE)?;
        let current = slot.as_ref().map_err(|_| UNAVAILABLE)?;
        let mut next: Vec<Link> = current.iter().map(|l| (**l).clone()).collect();
        let item = next.iter_mut().find(|l| l.id == id).ok_or(UNAVAILABLE)?;
        item.check(user)?;
        let access = item.access.as_mut().ok_or(UNAVAILABLE)?;
        if let Some(all_toggles) = patch.all_toggles {
            access.all_toggles = all_toggles;
            if all_toggles {
                access.toggles.clear();
            }
        }
        if let Some(owned) = patch.owned {
            access.owned = owned;
            if !owned {
                access.avatars.clear();
            }
        }
        if let Some(mut public) = patch.public {
            if !public.share {
                public.add = false;
            }
            access.public = public;
        }
        if let Some(osc) = patch.osc {
            access.osc = osc;
        }
        if !item.valid() {
            return Err(SAVE.into());
        }
        let updated = Arc::new(item.clone());
        let stored = StoredLinks {
            links: next.clone(),
        };
        let temp = seal(&self.path, LINKS_PURPOSE, &stored)?;
        temp.persist(&*self.path).map_err(|_| SAVE)?;
        let _ = std::fs::remove_file(&*self.legacy_path);
        *slot = Ok(next.into_iter().map(Arc::new).collect());
        Ok(updated)
    }

    pub fn forget_one(&self, id: &str) -> Result<()> {
        let _write = self.write_lock.lock().map_err(|_| REMOVE)?;
        let mut slot = self.values.lock().map_err(|_| REMOVE)?;
        let current = match slot.as_ref() {
            Ok(list) => list.clone(),
            Err(_) => return self.forget_all_locked(&mut slot),
        };
        let next: Vec<Link> = current
            .into_iter()
            .filter(|l| l.id != id)
            .map(|l| (*l).clone())
            .collect();
        if next.is_empty() {
            return self.forget_all_locked(&mut slot);
        }
        let stored = StoredLinks {
            links: next.clone(),
        };
        let temp = seal(&self.path, LINKS_PURPOSE, &stored)?;
        if temp.persist(&*self.path).is_err() {
            let _ = sealed::remove_or_revoke(&self.path);
            *slot = Err(REMOVE.into());
            return Err(REMOVE.into());
        }
        let _ = std::fs::remove_file(&*self.legacy_path);
        *slot = Ok(next.into_iter().map(Arc::new).collect());
        Ok(())
    }

    pub fn forget_all(&self) -> Result<()> {
        let _write = self.write_lock.lock().map_err(|_| REMOVE)?;
        let mut slot = self.values.lock().map_err(|_| REMOVE)?;
        self.forget_all_locked(&mut slot)
    }

    fn forget_all_locked(&self, slot: &mut Result<Vec<Arc<Link>>>) -> Result<()> {
        let current_ok = sealed::remove_or_revoke(&self.path);
        let legacy_ok = sealed::remove_or_revoke(&self.legacy_path);
        if !(current_ok && legacy_ok) {
            *slot = Err(REMOVE.into());
            return Err(REMOVE.into());
        }
        *slot = Ok(Vec::new());
        Ok(())
    }
}
