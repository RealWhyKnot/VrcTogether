use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;
use windows_dpapi::{Scope, decrypt_data, encrypt_data};
use zeroize::Zeroizing;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Limit,
    Crypto,
    Format,
}

pub fn unseal<Record: DeserializeOwned>(
    path: &Path,
    purpose: &[u8],
    limit: usize,
) -> Result<Option<Record>, Error> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::Io(error)),
    };
    let max_read = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    let mut encrypted = Vec::new();
    file.take(max_read)
        .read_to_end(&mut encrypted)
        .map_err(Error::Io)?;
    if encrypted.is_empty() || encrypted.len() > limit {
        return Err(Error::Limit);
    }
    let bytes = Zeroizing::new(
        decrypt_data(&encrypted, Scope::User, Some(purpose)).map_err(|_| Error::Crypto)?,
    );
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| Error::Format)
}

pub fn seal(
    path: &Path,
    purpose: &[u8],
    limit: usize,
    value: &impl Serialize,
) -> Result<NamedTempFile, Error> {
    let bytes = Zeroizing::new(serde_json::to_vec(value).map_err(|_| Error::Format)?);
    if bytes.len() > limit {
        return Err(Error::Limit);
    }
    let encrypted = encrypt_data(&bytes, Scope::User, Some(purpose)).map_err(|_| Error::Crypto)?;
    if encrypted.len() > limit {
        return Err(Error::Limit);
    }
    let parent = path
        .parent()
        .ok_or_else(|| Error::Io(io::Error::new(ErrorKind::InvalidInput, "missing parent")))?;
    let mut temp = NamedTempFile::new_in(parent).map_err(Error::Io)?;
    temp.write_all(&encrypted).map_err(Error::Io)?;
    temp.as_file().sync_all().map_err(Error::Io)?;
    Ok(temp)
}

pub fn remove_or_revoke(path: &Path) -> bool {
    let marker = path.with_extension("revoked");
    let remove = |target: &Path| {
        !fs::remove_file(target).is_err_and(|error| error.kind() != ErrorKind::NotFound)
    };
    if !remove(path) || !remove(&marker) {
        let _ = File::create_new(marker);
        return false;
    }
    true
}
