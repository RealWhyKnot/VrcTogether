use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

const PROFILE_ERROR: &str = "Paste a VRChat profile link or user ID.";
const INSTANCE_ERROR: &str = "Use a VRChat link with an instance ID.";

fn valid_id(value: &str, prefix: &str) -> bool {
    value
        .strip_prefix(prefix)
        .is_some_and(|id| id.len() == 36 && Uuid::try_parse(id).is_ok())
}

fn clean_url(input: &str) -> Option<Url> {
    if input
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    let url = Url::parse(input).ok()?;
    (url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

fn vrchat_site(url: &Url) -> bool {
    url.scheme() == "https" && matches!(url.host_str(), Some("vrchat.com" | "www.vrchat.com"))
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct UserId(String);

impl UserId {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let value = value.trim();
        if value.len() > 1024 {
            return Err(PROFILE_ERROR);
        }
        let url = clean_url(value);
        let id = match &url {
            Some(link) if vrchat_site(link) => link
                .path()
                .trim_end_matches('/')
                .strip_prefix("/home/user/")
                .ok_or(PROFILE_ERROR)?,
            _ => value,
        };
        valid_id(id, "usr_")
            .then(|| Self(id.to_ascii_lowercase()))
            .ok_or(PROFILE_ERROR)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for UserId {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct AvatarId(String);

impl AvatarId {
    pub fn from_input(value: &str) -> Option<Self> {
        let value = value.trim();
        if value.len() > 1024 {
            return None;
        }
        if let Some(id) = Self::parse(value) {
            return Some(id);
        }
        let url = clean_url(value).filter(vrchat_site)?;
        Self::parse(
            url.path()
                .trim_end_matches('/')
                .strip_prefix("/home/avatar/")?,
        )
    }

    pub fn parse(value: &str) -> Option<Self> {
        valid_id(value, "avtr_").then(|| Self(value.to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for AvatarId {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value).ok_or("Invalid avatar ID.")
    }
}

fn token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn valid_modifier(value: &str) -> bool {
    match value.split_once('(') {
        None => token(value),
        Some((name, arg)) => token(name) && arg.strip_suffix(')').is_some_and(token),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Launch {
    location: String,
    short_name: Option<String>,
}

impl Launch {
    pub fn from_location(location: &str) -> Option<Self> {
        if location.len() > 2048 {
            return None;
        }
        let (world, instance) = location.split_once(':')?;
        let mut parts = instance.split('~');
        let id = parts.next()?;
        (valid_id(world, "wrld_") && id.len() <= 128 && token(id) && parts.all(valid_modifier))
            .then(|| Self {
                location: location.into(),
                short_name: None,
            })
    }

    pub fn parse(input: &str) -> Result<Self, &'static str> {
        let value = input.trim();
        if value.len() > 4096 {
            return Err(INSTANCE_ERROR);
        }
        if let Some(launch) = Self::from_location(value) {
            return Ok(launch);
        }
        let url = clean_url(value).ok_or(INSTANCE_ERROR)?;
        let scheme_link = url.scheme() == "vrchat"
            && url.host_str() == Some("launch")
            && matches!(url.path(), "" | "/");
        if !(scheme_link || vrchat_site(&url) && url.path().trim_end_matches('/') == "/home/launch")
        {
            return Err(INSTANCE_ERROR);
        }

        let (mut id, mut world, mut instance, mut short_name) = (None, None, None, None);
        for (key, value) in url.query_pairs() {
            let target = match key.as_ref() {
                "id" => &mut id,
                "worldId" => &mut world,
                "instanceId" => &mut instance,
                "shortName" => &mut short_name,
                _ => continue,
            };
            if target.replace(value.into_owned()).is_some() {
                return Err(INSTANCE_ERROR);
            }
        }
        let location = match (id, world, instance) {
            (Some(loc), None, None) | (None, Some(loc), None) => loc,
            (None, Some(world), Some(instance)) => format!("{world}:{instance}"),
            _ => return Err(INSTANCE_ERROR),
        };
        let mut launch = Self::from_location(&location).ok_or(INSTANCE_ERROR)?;
        if let Some(name) = short_name {
            if !token(&name) || name.len() > 64 {
                return Err(INSTANCE_ERROR);
            }
            launch.short_name = Some(name);
        }
        Ok(launch)
    }

    pub fn location(&self) -> &str {
        &self.location
    }

    pub fn same_room(&self, location: &str) -> bool {
        self.location.eq_ignore_ascii_case(location)
    }

    pub fn url(&self) -> String {
        let mut result = format!("vrchat://launch?ref=vrchat.com&id={}", self.location);
        if let Some(code) = &self.short_name {
            result.push_str("&shortName=");
            result.push_str(code);
        }
        result
    }

    pub fn instance(&self) -> &str {
        self.location
            .split_once(':')
            .map_or("", |(_, id)| id.split('~').next().unwrap_or_default())
    }
}

impl TryFrom<String> for Launch {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<Launch> for String {
    fn from(launch: Launch) -> Self {
        launch.url()
    }
}
