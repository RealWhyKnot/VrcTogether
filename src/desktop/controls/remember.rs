use super::protocol::{PublicAccess, Result, Revocation};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tempfile::NamedTempFile;
use vrctogether::{
    api::{Avatar, Library},
    links::{AvatarId, UserId},
    osc::{Snapshot, valid_toggle},
    sealed,
};
use zeroize::Zeroize;

const PURPOSE: &[u8] = b"app.vrctogether.desktop/avatar-link/1";
const LIMIT: usize = 8 * 1024 * 1024;
pub(super) const PUBLIC_LIMIT: usize = 256;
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
    toggles: BTreeMap<AvatarId, Vec<String>>,
}

impl Access {
    pub fn new(user: UserId) -> Self {
        Self {
            user,
            owned: false,
            avatars: Vec::new(),
            public: PublicAccess::default(),
            all_toggles: false,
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

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    pub secret: [u8; 32],
    pub access: Option<Access>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

impl Link {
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
}

#[derive(Clone)]
pub(super) struct Store {
    path: Arc<PathBuf>,
    value: Arc<Mutex<Result<Option<Arc<Link>>>>>,
}

fn read(path: &Path) -> Result<Option<Arc<Link>>> {
    if path.with_extension("revoked").try_exists().unwrap_or(true) {
        return Err(REMOVE.into());
    }
    let Some(link) = unseal::<Link>(path, PURPOSE)? else {
        return Ok(None);
    };
    if link.secret == [0; 32] || !link.access.as_ref().is_none_or(Access::valid) {
        return Err(UNAVAILABLE.into());
    }
    Ok(Some(Arc::new(link)))
}

fn unseal<Record: DeserializeOwned>(path: &Path, purpose: &[u8]) -> Result<Option<Record>> {
    sealed::unseal(path, purpose, LIMIT).map_err(|_| UNAVAILABLE.into())
}

fn seal(path: &Path, purpose: &[u8], value: &impl Serialize) -> Result<NamedTempFile> {
    sealed::seal(path, purpose, LIMIT, value).map_err(|_| SAVE.into())
}

impl Store {
    pub fn open(dir: &Path) -> Self {
        let path = dir.join("avatar-link.bin");
        Self {
            value: Arc::new(Mutex::new(read(&path))),
            path: Arc::new(path),
        }
    }

    pub fn link(&self) -> Result<Option<Arc<Link>>> {
        self.value.lock().map_err(|_| UNAVAILABLE)?.clone()
    }

    pub fn menus_dir(&self) -> PathBuf {
        self.path.with_file_name("menus")
    }

    pub fn public_path(&self, user: &UserId) -> PathBuf {
        self.public_file(user).0
    }

    fn public_file(&self, user: &UserId) -> (PathBuf, String) {
        let purpose = format!("app.vrctogether.desktop/public-avatars/1/{}", user.as_str());
        let key = URL_SAFE_NO_PAD.encode(Sha256::digest(purpose.as_bytes()));
        (
            self.path.with_file_name(format!("public-{key}.bin")),
            purpose,
        )
    }

    pub async fn public_list(&self, user: &UserId) -> Result<Vec<Avatar>> {
        let (path, purpose) = self.public_file(user);
        tokio::task::spawn_blocking(move || {
            let items = unseal::<Vec<Avatar>>(&path, purpose.as_bytes())
                .map_err(|_| PUBLIC_ERROR)?
                .unwrap_or_default();
            if items.len() > PUBLIC_LIMIT
                || !Library::valid(&items)
                || !items.iter().all(|item| item.public)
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
        gate: &Revocation,
    ) -> Result<Vec<Avatar>> {
        let (path, purpose) = self.public_file(user);
        let permission = gate.clone();
        tokio::task::spawn_blocking(move || {
            let temp = seal(&path, purpose.as_bytes(), &items)?;
            permission.apply(|| temp.persist(&path).map(|_| ()).map_err(|_| SAVE))?;
            Ok(items)
        })
        .await
        .map_err(|_| SAVE)?
    }

    pub async fn save(&self, link: Link, gate: &Revocation) -> Result<()> {
        let store = self.clone();
        let permission = gate.clone();
        let result = tokio::task::spawn_blocking(move || {
            let temp = seal(&store.path, PURPOSE, &link)?;
            permission.apply(|| {
                let mut value = store.value.lock().map_err(|_| SAVE)?;
                temp.persist(store.path.as_path()).map_err(|_| SAVE)?;
                *value = Ok(Some(Arc::new(link)));
                Ok(())
            })
        })
        .await
        .unwrap_or_else(|_| Err(SAVE.into()));
        if result.is_err() {
            gate.apply(|| self.forget().map_err(|_| REMOVE))?;
        }
        result
    }

    pub fn forget(&self) -> Result<()> {
        let mut value = self.value.lock().map_err(|_| REMOVE)?;
        if !sealed::remove_or_revoke(&self.path) {
            *value = Err(REMOVE.into());
            return Err(REMOVE.into());
        }
        *value = Ok(None);
        Ok(())
    }
}
