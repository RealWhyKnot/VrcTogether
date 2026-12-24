use base64::{Engine, engine::general_purpose::STANDARD};
use minisign::{PublicKey, PublicKeyBox, SignatureBox, verify};
use serde_json::json;
use std::{env, error::Error, fs, io::Cursor, path::Path};
use url::Url;
use vrctogether::{config::atomic_write, feed::Feed};

fn decode(input: &str) -> Result<String, Box<dyn Error>> {
    Ok(String::from_utf8(STANDARD.decode(input.trim())?)?)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (endpoint, key, directory, semver_version, tag_version) = match args.as_slice() {
        [endpoint, key, directory] => (
            endpoint.as_str(),
            key.as_str(),
            directory.as_str(),
            env!("CARGO_PKG_VERSION"),
            env!("CARGO_PKG_VERSION"),
        ),
        [endpoint, key, directory, semver_version, tag_version] => (
            endpoint.as_str(),
            key.as_str(),
            directory.as_str(),
            semver_version.as_str(),
            tag_version.as_str(),
        ),
        _ => {
            return Err(
                "Expected a release feed URL, public key file, staging directory, and optional versions."
                    .into(),
            );
        }
    };
    let feed = Feed::parse(endpoint)?;
    let name = format!("VrcTogether-{tag_version}-x64-setup.exe");
    let path = Path::new(directory);
    let url = format!("{}/releases/download/v{tag_version}/{name}", feed.repo);
    if !feed.accepts(&Url::parse(&url)?, semver_version) {
        return Err("Only stable releases can use this feed.".into());
    }
    let public = PublicKey::from_box(PublicKeyBox::from_string(&decode(&fs::read_to_string(
        key,
    )?)?)?)?;
    let encoded = fs::read_to_string(path.join(format!("{name}.sig")))?;
    let signature = SignatureBox::from_string(&decode(&encoded)?)?;
    let data = fs::read(path.join(name))?;
    if !data.starts_with(b"MZ") || data.len() > 128 * 1024 * 1024 {
        return Err("Check the Windows installer format and size.".into());
    }
    verify(&public, &signature, Cursor::new(data), true, false, false)?;
    let comment = signature.trusted_comment()?;
    if comment.split('\t').find_map(|v| v.strip_prefix("version:")) != Some(semver_version) {
        return Err(
            "Installer version is missing or incorrect. Check the Tauri CLI version.".into(),
        );
    }
    let manifest = json!({
        "version": semver_version,
        "platforms": {"windows-x86_64": {"signature": encoded.trim(), "url": url}}
    });
    atomic_write(
        &path.join("latest.json"),
        &serde_json::to_vec_pretty(&manifest)?,
    )?;
    Ok(())
}
