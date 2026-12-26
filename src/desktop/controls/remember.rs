use super::protocol::{Result, Revocation};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tempfile::NamedTempFile;
use vrctogether::{
    api::{Avatar, Library},
    links::{AvatarId, UserId},
    osc::{Snapshot, valid_toggle},
};
use windows_dpapi::{Scope, decrypt_data, encrypt_data};
use zeroize::{Zeroize, Zeroizing};

const PURPOSE: &[u8] = b"app.vrctogether.desktop/avatar-link/1";
const LIMIT: usize = 8 * 1024 * 1024;
const UNAVAILABLE: &str = "Can’t read this saved connection. Forget it and pair again.";
const SAVE: &str = "Couldn’t save access on this PC. Check your storage and try again.";
const REMOVE: &str =
    "Couldn’t delete saved access. Try Forget friend again before reopening the app.";
pub(super) const WRONG_USER: &str = "Open VRChat with the account that shared these controls.";

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Access {
    pub user: UserId,
    pub avatars: Vec<Avatar>,
    toggles: BTreeMap<AvatarId, Vec<String>>,
}

impl Access {
    pub fn new(user: UserId) -> Self {
        Self {
            user,
            avatars: Vec::new(),
            toggles: BTreeMap::new(),
        }
    }

    pub fn update(&mut self, id: &AvatarId, names: &[String], library: Option<&Library>) {
        self.avatars = library.map_or_else(Vec::new, |l| l.avatars.clone());
        if names.is_empty() {
            self.toggles.remove(id);
        } else {
            self.toggles.insert(id.clone(), names.to_vec());
        }
    }

    pub fn selection(&self, snapshot: &Snapshot) -> Vec<String> {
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
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(UNAVAILABLE.into()),
    };
    let mut encrypted = Vec::new();
    file.take(LIMIT as u64 + 1)
        .read_to_end(&mut encrypted)
        .map_err(|_| UNAVAILABLE)?;
    if encrypted.is_empty() || encrypted.len() > LIMIT {
        return Err(UNAVAILABLE.into());
    }
    let bytes = Zeroizing::new(
        decrypt_data(&encrypted, Scope::User, Some(PURPOSE)).map_err(|_| UNAVAILABLE)?,
    );
    let link: Link = serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE)?;
    if link.secret == [0; 32] || !link.access.as_ref().is_none_or(Access::valid) {
        return Err(UNAVAILABLE.into());
    }
    Ok(Some(Arc::new(link)))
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

    pub async fn save(&self, link: Link, gate: &Revocation) -> Result<()> {
        let store = self.clone();
        let permission = gate.clone();
        let result = tokio::task::spawn_blocking(move || {
            let bytes = Zeroizing::new(serde_json::to_vec(&link).map_err(|_| SAVE)?);
            if bytes.len() > LIMIT {
                return Err(SAVE.into());
            }
            let encrypted = encrypt_data(&bytes, Scope::User, Some(PURPOSE)).map_err(|_| SAVE)?;
            if encrypted.len() > LIMIT {
                return Err(SAVE.into());
            }
            let mut temp =
                NamedTempFile::new_in(store.path.parent().ok_or(SAVE)?).map_err(|_| SAVE)?;
            temp.write_all(&encrypted).map_err(|_| SAVE)?;
            temp.as_file().sync_all().map_err(|_| SAVE)?;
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
        let marker = self.path.with_extension("revoked");
        let remove = |path: &Path| {
            !fs::remove_file(path).is_err_and(|error| error.kind() != ErrorKind::NotFound)
        };
        if !remove(&self.path) || !remove(&marker) {
            let _ = File::create_new(marker);
            *value = Err(REMOVE.into());
            return Err(REMOVE.into());
        }
        *value = Ok(None);
        Ok(())
    }
}
