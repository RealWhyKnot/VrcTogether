use super::protocol::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use vrctogether::{
    config::{is_unsafe_text_char, sanitize_text},
    links::{AvatarId, UserId},
    osc::ParamValue,
    sealed,
};

pub(super) const MAX_LOOKS_PER_AVATAR: usize = 24;
const MAX_AVATARS: usize = 128;
const MAX_PARAMS_PER_LOOK: usize = 512;
const LIMIT: usize = 4 * 1024 * 1024;
const BAD_NAME: &str = "Enter a look name up to 40 characters long.";
const SAVE_ERR: &str = "Couldn’t save avatar looks on this PC.";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SavedLook {
    pub name: String,
    pub values: BTreeMap<String, ParamValue>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredLooks {
    avatars: BTreeMap<AvatarId, Vec<SavedLook>>,
}

pub(super) struct LookStore {
    path: PathBuf,
    purpose: String,
    data: StoredLooks,
}

pub(super) fn clean_name(raw: &str) -> Result<String> {
    let name = sanitize_text(raw, 40);
    if name.is_empty() || name.chars().any(is_unsafe_text_char) {
        return Err(BAD_NAME.into());
    }
    Ok(name)
}

impl LookStore {
    pub fn open(base_dir: &Path, user: Option<&UserId>) -> Self {
        let key_part = user.map_or("local", UserId::as_str);
        let purpose = format!("app.vrctogether.desktop/avatar-looks/1/{key_part}");
        let hash = URL_SAFE_NO_PAD.encode(Sha256::digest(purpose.as_bytes()));
        let path = base_dir.join(format!("looks-{hash}.bin"));
        let data = sealed::unseal::<StoredLooks>(&path, purpose.as_bytes(), LIMIT)
            .ok()
            .flatten()
            .filter(valid_store)
            .unwrap_or_default();
        Self {
            path,
            purpose,
            data,
        }
    }

    pub fn names(&self, avatar: &AvatarId) -> Vec<String> {
        self.data
            .avatars
            .get(avatar)
            .map(|list| list.iter().map(|look| look.name.clone()).collect())
            .unwrap_or_default()
    }

    pub fn get(&self, avatar: &AvatarId, index: usize) -> Option<&SavedLook> {
        self.data.avatars.get(avatar)?.get(index)
    }

    fn prepare_save(
        &self,
        avatar: &AvatarId,
        raw_name: &str,
        values: BTreeMap<String, ParamValue>,
    ) -> Result<StoredLooks> {
        let name = clean_name(raw_name)?;
        if values.is_empty() || values.len() > MAX_PARAMS_PER_LOOK {
            return Err("No toggles available to save in this look.".into());
        }
        if !self.data.avatars.contains_key(avatar) && self.data.avatars.len() >= MAX_AVATARS {
            return Err("Look storage is full. Remove an old look first.".into());
        }
        let mut next = self.data.clone();
        let list = next.avatars.entry(avatar.clone()).or_default();
        if let Some(existing) = list.iter_mut().find(|l| l.name.eq_ignore_ascii_case(&name)) {
            existing.name = name;
            existing.values = values;
        } else {
            if list.len() >= MAX_LOOKS_PER_AVATAR {
                return Err("You can save up to 24 looks per avatar.".into());
            }
            list.push(SavedLook { name, values });
        }
        Ok(next)
    }

    fn prepare_delete(&self, avatar: &AvatarId, index: usize) -> Option<StoredLooks> {
        let existing = self.data.avatars.get(avatar)?;
        if index >= existing.len() {
            return None;
        }
        let mut next = self.data.clone();
        if let Some(list) = next.avatars.get_mut(avatar) {
            list.remove(index);
            if list.is_empty() {
                next.avatars.remove(avatar);
            }
        }
        Some(next)
    }

    pub async fn save_look_async(
        &mut self,
        avatar: &AvatarId,
        raw_name: &str,
        values: BTreeMap<String, ParamValue>,
    ) -> Result<()> {
        let next = self.prepare_save(avatar, raw_name, values)?;
        let path = self.path.clone();
        let purpose = self.purpose.clone();
        let saved = tokio::task::spawn_blocking(move || {
            persist_stored(&path, &purpose, &next)?;
            Ok::<_, String>(next)
        })
        .await
        .map_err(|_| SAVE_ERR)??;
        self.data = saved;
        Ok(())
    }

    pub async fn delete_look_async(&mut self, avatar: &AvatarId, index: usize) -> Result<bool> {
        let Some(next) = self.prepare_delete(avatar, index) else {
            return Ok(false);
        };
        let path = self.path.clone();
        let purpose = self.purpose.clone();
        let saved = tokio::task::spawn_blocking(move || {
            persist_stored(&path, &purpose, &next)?;
            Ok::<_, String>(next)
        })
        .await
        .map_err(|_| SAVE_ERR)??;
        self.data = saved;
        Ok(true)
    }
}

fn persist_stored(path: &Path, purpose: &str, data: &StoredLooks) -> Result<()> {
    let temp = sealed::seal(path, purpose.as_bytes(), LIMIT, data).map_err(|_| SAVE_ERR)?;
    temp.persist(path).map_err(|_| SAVE_ERR)?;
    Ok(())
}

fn valid_store(store: &StoredLooks) -> bool {
    store.avatars.len() <= MAX_AVATARS
        && store.avatars.values().all(|list| {
            list.len() <= MAX_LOOKS_PER_AVATAR
                && list.iter().all(|look| {
                    !look.name.trim().is_empty()
                        && look.name.chars().count() <= 40
                        && !look.name.chars().any(is_unsafe_text_char)
                        && look.values.len() <= MAX_PARAMS_PER_LOOK
                        && look.values.values().all(|v| v.is_valid())
                })
        })
}
