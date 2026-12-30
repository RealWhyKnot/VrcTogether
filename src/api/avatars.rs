use super::{Api, Client, Failure, Policy, Url, bounded, sleep};
use crate::{
    config::sanitize_text,
    links::{AvatarId, UserId},
};
use image::{ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder};
use reqwest::{RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::Cursor,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub const MAX_AVATARS: usize = 8192;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Avatar {
    pub id: AvatarId,
    pub name: String,
    pub purchased: bool,
    #[serde(default)]
    pub public: bool,
    #[serde(default)]
    pub favorite: bool,
    image: Option<String>,
}

impl Avatar {
    pub fn has_image(&self) -> bool {
        self.image.as_deref().and_then(thumbnail).is_some()
    }
}

#[derive(Clone)]
pub struct Library {
    pub avatars: Vec<Avatar>,
    source: Option<(Api, Client)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    id: AvatarId,
    name: String,
    author_id: String,
    thumbnail_image_url: Option<String>,
    release_status: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wearing {
    id: UserId,
    current_avatar: AvatarId,
}

impl Wearing {
    async fn check(reply: Response, owner: &UserId, current: &AvatarId) -> Result<(), Failure> {
        Api::success(&reply)?;
        let value: serde_json::Value = Api::json(reply).await?;
        if value.get("requiresTwoFactorAuth").is_some() {
            return Err(Failure::Expired);
        }
        let wearing: Self = serde_json::from_value(value).map_err(|_| Failure::Invalid)?;
        if wearing.id != *owner || wearing.current_avatar != *current {
            return Err(Failure::Forbidden);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AvatarKind {
    Uploaded,
    Purchased,
    Favorite,
    Public,
}

impl Record {
    fn avatar(self, kind: AvatarKind) -> Option<Avatar> {
        let name = sanitize_text(&self.name, 100).trim().to_owned();
        if name.is_empty()
            || matches!(
                self.release_status.as_deref(),
                Some("hidden" | "blocked" | "deleted")
            )
        {
            return None;
        }
        Some(Avatar {
            id: self.id,
            name,
            purchased: kind == AvatarKind::Purchased,
            public: kind == AvatarKind::Public,
            favorite: kind == AvatarKind::Favorite,
            image: self
                .thumbnail_image_url
                .filter(|url| thumbnail(url).is_some()),
        })
    }
}

impl Api {
    async fn avatar_request(&self, request: RequestBuilder) -> Result<Response, Failure> {
        let limit = || {
            self.next_avatar_request
                .lock()
                .map_err(|_| Failure::Network)
        };
        if let Some(until) = *limit()?
            && let Some(wait) = until.checked_duration_since(Instant::now())
        {
            return Err(Failure::RateLimited(wait.as_secs().saturating_add(1)));
        }
        let result = self.send(request).await;
        if let Err(Failure::RateLimited(seconds)) = result {
            let mut next = limit()?;
            *next = (*next).max(Some(Instant::now() + Duration::from_secs(seconds)));
        }
        result
    }

    pub async fn verify_wearing(&self, owner: &UserId, current: &AvatarId) -> Result<(), Failure> {
        let reply = self
            .avatar_request(self.client.get(self.endpoint("auth/user")))
            .await?;
        Wearing::check(reply, owner, current).await
    }

    pub async fn public_avatar(&self, id: &AvatarId) -> Result<Avatar, Failure> {
        let endpoint = self.endpoint(&format!("avatars/{}", id.as_str()));
        let reply = self.avatar_request(self.client.get(endpoint)).await?;
        Self::success(&reply)?;
        let item: Record = Self::json(reply).await?;
        if item.id != *id || item.release_status.as_deref() != Some("public") {
            return Err(Failure::Forbidden);
        }
        item.avatar(AvatarKind::Public).ok_or(Failure::Invalid)
    }

    pub async fn select_public(&self, owner: &UserId, id: &AvatarId) -> Result<(), Failure> {
        let endpoint = self.endpoint(&format!("avatars/{}/select", id.as_str()));
        let reply = self.avatar_request(self.client.put(endpoint)).await?;
        Wearing::check(reply, owner, id).await
    }

    pub async fn library(&self, owner: &UserId, current: &AvatarId) -> Result<Library, Failure> {
        self.verify_wearing(owner, current).await?;
        let mut included = HashSet::new();
        let mut avatars = Vec::new();
        for (kind, path, size) in [
            (AvatarKind::Uploaded, "avatars", 50),
            (AvatarKind::Purchased, "avatars/licensed", 100),
            (AvatarKind::Favorite, "avatars/favorites", 100),
        ] {
            let mut seen = HashSet::new();
            for offset in (0..=MAX_AVATARS).step_by(size) {
                sleep(Duration::from_millis(150)).await;
                let mut request = self
                    .client
                    .get(self.endpoint(path))
                    .query(&[("n", size), ("offset", offset)]);
                if kind == AvatarKind::Uploaded {
                    request = request.query(&[
                        ("user", "me"),
                        ("releaseStatus", "all"),
                        ("sort", "updated"),
                        ("order", "descending"),
                    ]);
                } else if kind == AvatarKind::Favorite {
                    request = request.query(&[("releaseStatus", "public")]);
                }
                let reply = self.avatar_request(request).await?;
                Self::success(&reply)?;
                let items: Vec<Record> = Self::json(reply).await?;
                let count = items.len();
                if count > size || offset + count > MAX_AVATARS {
                    return Err(Failure::Invalid);
                }
                let before = seen.len();
                for item in items {
                    if kind == AvatarKind::Uploaded && item.author_id != owner.as_str() {
                        return Err(Failure::Forbidden);
                    }
                    if !seen.insert(item.id.clone()) {
                        continue;
                    }
                    if kind == AvatarKind::Favorite
                        && item.release_status.as_deref() != Some("public")
                    {
                        continue;
                    }
                    if let Some(avatar) = item.avatar(kind)
                        && included.insert(avatar.id.clone())
                    {
                        avatars.push(avatar);
                    }
                }
                if count < size {
                    break;
                }
                if seen.len() == before {
                    return Err(Failure::Invalid);
                }
            }
        }
        if avatars.len() > MAX_AVATARS {
            return Err(Failure::Invalid);
        }
        Library::from_avatars(avatars, Some(self.clone()))
    }
}

impl Library {
    pub fn valid(avatars: &[Avatar]) -> bool {
        let mut seen = HashSet::new();
        avatars.len() <= MAX_AVATARS
            && avatars.iter().all(|a| {
                seen.insert(&a.id)
                    && !(a.public && a.purchased)
                    && !(a.favorite && (a.public || a.purchased))
                    && !a.name.is_empty()
                    && sanitize_text(&a.name, 100) == a.name
                    && a.image
                        .as_deref()
                        .is_none_or(|url| thumbnail(url).is_some())
            })
    }

    pub fn from_avatars(avatars: Vec<Avatar>, api: Option<Api>) -> Result<Self, Failure> {
        let Some(api) = api else {
            return Ok(Self {
                avatars,
                source: None,
            });
        };
        let media = Client::builder()
            .https_only(true)
            .min_tls_version(reqwest::tls::Version::TLS_1_2)
            .user_agent(&api.agent)
            .redirect(Policy::none())
            .timeout(Duration::from_secs(6))
            .connect_timeout(Duration::from_secs(3))
            .build()
            .map_err(|_| Failure::Network)?;
        Ok(Self {
            avatars,
            source: Some((api, media)),
        })
    }
}

fn thumbnail(value: &str) -> Option<Url> {
    let mut parts = value.strip_prefix(super::ORIGIN)?.split('/');
    let endpoint = parts.next()?;
    let file = parts.next()?.strip_prefix("file_")?;
    let version = parts.next()?;
    let size = parts.next()?;
    if parts.next().is_some()
        || file.len() != 36
        || Uuid::try_parse(file).is_err()
        || !version.bytes().all(|b| b.is_ascii_digit())
        || version.len() > 10
        || version.parse::<u32>().ok()? == 0
        || !matches!(
            (endpoint, size),
            ("image", "64" | "128" | "256" | "512" | "1024") | ("file", "thumbnail" | "file")
        )
    {
        return None;
    }
    Url::parse(value).ok()
}

impl Library {
    pub async fn image(&self, slot: usize) -> Result<Vec<u8>, Failure> {
        let (api, media) = self.source.as_ref().ok_or(Failure::Invalid)?;
        let avatar = self.avatars.get(slot).ok_or(Failure::Invalid)?;
        let checked;
        let avatar = if avatar.public {
            checked = api.public_avatar(&avatar.id).await?;
            &checked
        } else {
            avatar
        };
        let url = avatar
            .image
            .as_deref()
            .and_then(thumbnail)
            .ok_or(Failure::Invalid)?;
        let request = api.client.get(url).timeout(Duration::from_secs(6));
        let mut reply = api.avatar_request(request).await?;
        if reply.status().is_redirection() {
            let redirect = reply
                .headers()
                .get("location")
                .and_then(|header| header.to_str().ok())
                .and_then(|s| Url::parse(s).ok())
                .ok_or(Failure::Invalid)?;
            if redirect.scheme() != "https"
                || !redirect.username().is_empty()
                || redirect.password().is_some()
                || redirect.port().is_some()
                || redirect.fragment().is_some()
                || !matches!(
                    redirect.host_str(),
                    Some(
                        "files.vrchat.cloud"
                            | "d348imysud55la.cloudfront.net"
                            | "assets.vrchat.com"
                    )
                )
            {
                return Err(Failure::Invalid);
            }
            reply = api.avatar_request(media.get(redirect)).await?;
        }
        Api::success(&reply)?;
        let bytes = bounded(reply, 2 * 1024 * 1024)
            .await
            .map_err(|_| Failure::Invalid)?;
        tokio::task::spawn_blocking(move || resize(bytes))
            .await
            .map_err(|_| Failure::Invalid)?
    }
}

fn resize(bytes: Vec<u8>) -> Result<Vec<u8>, Failure> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| Failure::Invalid)?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ) {
        return Err(Failure::Invalid);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(24 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|_| Failure::Invalid)?
        .thumbnail(384, 288)
        .into_rgb8();
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 82)
        .encode_image(&image)
        .map_err(|_| Failure::Invalid)?;
    (jpeg.len() <= 128 * 1024)
        .then_some(jpeg)
        .ok_or(Failure::Invalid)
}
