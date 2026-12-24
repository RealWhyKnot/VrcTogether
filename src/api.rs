use crate::{
    config::{is_unsafe_text_char, sanitize_text},
    links::UserId,
    net::bounded,
    session::Room,
};
use reqwest::{
    Client, RequestBuilder, Response, StatusCode,
    cookie::{CookieStore, Jar},
    header::RETRY_AFTER,
    redirect::Policy,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::BTreeSet, sync::Arc, time::Duration};
use tokio::time::{Instant, sleep, timeout_at};
use url::Url;

pub const ORIGIN: &str = "https://api.vrchat.cloud/api/1/";
const RESPONSE_LIMIT: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Network,
    Timeout,
    RateLimited(u64),
    Expired,
    Declined,
    Forbidden,
    Invalid,
    Http(u16),
}

impl Failure {
    pub fn message(self) -> String {
        match self {
            Self::Network => "Can’t reach VRChat. Check your connection.".into(),
            Self::Timeout => "VRChat didn’t respond in time. Try again.".into(),
            Self::RateLimited(seconds) => {
                format!("VRChat is busy. Try again in {seconds} seconds.")
            }
            Self::Expired => "Your session expired. Sign in again.".into(),
            Self::Declined => "Sign-in was declined or expired. Try again.".into(),
            Self::Forbidden => {
                "VRChat declined this request. Check your account permissions.".into()
            }
            Self::Invalid => "VRChat sent an unexpected reply. Try again.".into(),
            Self::Http(code) => format!("VRChat returned HTTP {code}. Try again later."),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: UserId,
    pub display_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    device_code: String,
    user_code: String,
    verification_url_complete: String,
    expires_in: u64,
    #[serde(default)]
    interval: u64,
}

#[derive(Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub user_code: String,
    pub pixels: Vec<bool>,
}

impl Device {
    pub fn url(&self) -> Result<Url, Failure> {
        let url = Url::parse(&self.verification_url_complete).map_err(|_| Failure::Invalid)?;
        if url.scheme() != "https"
            || url.host_str() != Some("vrchat.com")
            || url.path() != "/home/device"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.fragment().is_some()
            || !(4..=32).contains(&self.user_code.len())
            || !self
                .user_code
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || self.device_code.is_empty()
            || self.device_code.len() > 512
            || self.device_code.bytes().any(|b| b.is_ascii_control())
            || !(1..=3600).contains(&self.expires_in)
            || self.interval > self.expires_in
        {
            return Err(Failure::Invalid);
        }
        let mut codes = url.query_pairs().filter(|(k, _)| k == "code");
        if codes.next().is_none_or(|(_, v)| v != self.user_code) || codes.next().is_some() {
            return Err(Failure::Invalid);
        }
        let mut url = Url::parse("https://vrchat.com/home/device").map_err(|_| Failure::Invalid)?;
        url.query_pairs_mut()
            .append_pair("code", &self.user_code)
            .append_pair("source", "app");
        Ok(url)
    }

    pub fn approval(&self) -> Result<Approval, Failure> {
        let qr = qrcode::QrCode::new(self.url()?.as_str()).map_err(|_| Failure::Invalid)?;
        let pixels = qr
            .to_colors()
            .into_iter()
            .map(|color| color == qrcode::Color::Dark)
            .collect();
        Ok(Approval {
            user_code: self.user_code.clone(),
            pixels,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Invite {
    Sent,
    Here,
    Offline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Presence {
    InWorld,
    Web,
    Offline,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub id: UserId,
    pub name: String,
    pub presence: Presence,
}

const FRIENDS_PAGE_SIZE: usize = 100;
const MAX_CONTACTS: usize = 500;

#[derive(Clone)]
pub struct Api {
    client: Client,
    origin: Url,
    jar: Arc<Jar>,
}

impl Api {
    pub fn new(origin: &str, agent: &str) -> Result<Self, Failure> {
        let origin = Url::parse(origin).map_err(|_| Failure::Invalid)?;
        let loopback = origin.scheme() == "http"
            && origin.host_str() == Some("127.0.0.1")
            && origin.port().is_some()
            && origin.username().is_empty()
            && origin.password().is_none()
            && origin.path() == "/"
            && origin.query().is_none()
            && origin.fragment().is_none();
        if origin.as_str() != ORIGIN && !loopback {
            return Err(Failure::Invalid);
        }
        let jar = Arc::new(Jar::default());
        let client = Client::builder()
            .https_only(!loopback)
            .min_tls_version(reqwest::tls::Version::TLS_1_2)
            .user_agent(agent)
            .cookie_provider(jar.clone())
            .redirect(Policy::none())
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(7))
            .build()
            .map_err(|_| Failure::Network)?;
        Ok(Self {
            client,
            origin,
            jar,
        })
    }

    pub fn has_session(&self) -> bool {
        let Some(cookies) = self.jar.cookies(&self.origin) else {
            return false;
        };
        let Ok(header) = cookies.to_str() else {
            return false;
        };
        header
            .split(';')
            .find_map(|p| p.trim().strip_prefix("auth="))
            .is_some_and(|value| !value.is_empty() && value.len() <= 2048)
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{path}", self.origin)
    }

    async fn send(&self, req: RequestBuilder) -> Result<Response, Failure> {
        let reply = req.send().await.map_err(|e| {
            if e.is_timeout() {
                Failure::Timeout
            } else {
                Failure::Network
            }
        })?;
        if reply.status() == StatusCode::TOO_MANY_REQUESTS {
            let seconds = reply
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(60)
                .clamp(5, 86400);
            return Err(Failure::RateLimited(seconds));
        }
        Ok(reply)
    }

    fn success(reply: &Response) -> Result<(), Failure> {
        match reply.status().as_u16() {
            200..300 => Ok(()),
            401 => Err(Failure::Expired),
            403 => Err(Failure::Forbidden),
            code => Err(Failure::Http(code)),
        }
    }

    async fn json<Body: DeserializeOwned>(reply: Response) -> Result<Body, Failure> {
        let data = bounded(reply, RESPONSE_LIMIT)
            .await
            .map_err(|_| Failure::Invalid)?;
        serde_json::from_slice(&data).map_err(|_| Failure::Invalid)
    }

    pub async fn account(&self) -> Result<Account, Failure> {
        let res = self
            .send(self.client.get(self.endpoint("auth/user")))
            .await?;
        Self::success(&res)?;
        let mut user: Account = Self::json(res).await?;
        let cleaned: String = user
            .display_name
            .trim()
            .chars()
            .filter(|c| !is_unsafe_text_char(*c))
            .collect();
        if cleaned.is_empty() || cleaned.len() > 512 {
            return Err(Failure::Invalid);
        }
        user.display_name = cleaned;
        Ok(user)
    }

    pub async fn start(&self) -> Result<Device, Failure> {
        let cfg = self.send(self.client.get(self.endpoint("config"))).await?;
        Self::success(&cfg)?;
        let res = self
            .send(self.client.post(self.endpoint("auth/device/code")))
            .await?;
        Self::success(&res)?;
        let device: Device = Self::json(res).await?;
        device.url()?;
        Ok(device)
    }

    pub async fn wait(&self, device: Device) -> Result<Account, Failure> {
        #[derive(Deserialize)]
        struct Status {
            status: Option<String>,
            user: Option<serde_json::Value>,
            error: Option<serde_json::Value>,
        }
        let _ = device.url()?;
        let mut interval = if device.interval == 0 {
            5
        } else {
            device.interval
        };
        let deadline = Instant::now() + Duration::from_secs(device.expires_in);
        timeout_at(deadline, async {
            loop {
                sleep(Duration::from_secs(interval)).await;
                if Instant::now() >= deadline {
                    return Err(Failure::Declined);
                }
                let request = self
                    .client
                    .post(self.endpoint("auth/device/status"))
                    .json(&serde_json::json!({"deviceCode":device.device_code}));
                let reply = self.send(request).await?;
                if !(reply.status().is_success() || reply.status() == StatusCode::BAD_REQUEST) {
                    Self::success(&reply)?;
                }
                let ok = reply.status().is_success();
                let status: Status = Self::json(reply).await?;
                if ok && status.user.as_ref().is_some_and(|v| v.is_object()) && self.has_session() {
                    return self.account().await;
                }
                let detail = status
                    .error
                    .as_ref()
                    .and_then(|v| v.as_str().or_else(|| v.get("message")?.as_str()))
                    .or(status.status.as_deref())
                    .unwrap_or_default();
                if detail.contains("slow_down") {
                    interval = interval.saturating_add(5);
                } else if detail != "pending" && !detail.contains("authorization_pending") {
                    return Err(Failure::Declined);
                }
            }
        })
        .await
        .map_err(|_| Failure::Declined)?
    }

    pub async fn logout(&self) -> Result<(), Failure> {
        let reply = self.send(self.client.put(self.endpoint("logout"))).await?;
        if reply.status() == StatusCode::UNAUTHORIZED {
            return Ok(());
        }
        Self::success(&reply)
    }

    async fn presence(&self, id: &UserId, room: &Room) -> Result<Option<Invite>, Failure> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Presence {
            state: Option<String>,
            location: Option<String>,
            traveling_to_location: Option<String>,
        }
        let response = self
            .send(
                self.client
                    .get(self.endpoint(&format!("users/{}", id.as_str()))),
            )
            .await?;
        Self::success(&response)?;
        let user: Presence = Self::json(response).await?;
        if [user.location, user.traveling_to_location]
            .iter()
            .flatten()
            .any(|loc| room.link.same_room(loc))
        {
            Ok(Some(Invite::Here))
        } else if user
            .state
            .is_some_and(|s| s.eq_ignore_ascii_case("offline"))
        {
            Ok(Some(Invite::Offline))
        } else {
            Ok(None)
        }
    }

    pub async fn invite(
        &self,
        id: &UserId,
        room: &Room,
        automatic: bool,
    ) -> Result<Invite, Failure> {
        if automatic {
            match self.presence(id, room).await {
                Ok(Some(result)) => return Ok(result),
                Err(e @ (Failure::Expired | Failure::RateLimited(_) | Failure::Forbidden)) => {
                    return Err(e);
                }
                _ => {}
            }
        }
        let location = room.link.location();
        let world_name = sanitize_text(&room.name, 200);
        let body =
            serde_json::json!({"instanceId":location,"worldId":location,"worldName":world_name});
        let req = self
            .client
            .post(self.endpoint(&format!("invite/{}", id.as_str())))
            .json(&body);
        let reply = self.send(req).await?;
        Self::success(&reply)?;
        Ok(Invite::Sent)
    }

    pub async fn friends(&self) -> Result<Vec<Contact>, Failure> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawFriend {
            id: String,
            display_name: Option<String>,
            state: Option<String>,
            location: Option<String>,
        }
        let mut contacts = Vec::new();
        let mut seen = BTreeSet::new();
        let mut requests = 0usize;
        for (offline, max_pages) in [(false, 3usize), (true, 2usize)] {
            for page in 0..max_pages {
                if contacts.len() >= MAX_CONTACTS {
                    break;
                }
                if requests > 0 {
                    sleep(Duration::from_millis(120)).await;
                }
                requests += 1;
                let offset = page * FRIENDS_PAGE_SIZE;
                let path = format!(
                    "auth/user/friends?offline={offline}&n={FRIENDS_PAGE_SIZE}&offset={offset}"
                );
                let req = self.client.get(self.endpoint(&path));
                let reply = self.send(req).await?;
                Self::success(&reply)?;
                let batch: Vec<RawFriend> = Self::json(reply).await?;
                let count = batch.len();
                for raw in batch {
                    if contacts.len() >= MAX_CONTACTS {
                        break;
                    }
                    let Ok(id) = UserId::parse(&raw.id) else {
                        continue;
                    };
                    if !seen.insert(id.clone()) {
                        continue;
                    }
                    let name = raw
                        .display_name
                        .as_deref()
                        .map(|s| sanitize_text(s, 80))
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "VRChat user".into());
                    let presence = if offline
                        || raw
                            .state
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case("offline"))
                    {
                        Presence::Offline
                    } else if raw.location.as_deref().is_some_and(|loc| {
                        let loc = loc.trim();
                        !loc.is_empty() && !loc.eq_ignore_ascii_case("offline")
                    }) {
                        Presence::InWorld
                    } else {
                        Presence::Web
                    };
                    contacts.push(Contact { id, name, presence });
                }
                if count < FRIENDS_PAGE_SIZE {
                    break;
                }
            }
        }
        contacts.sort_by(|a, b| {
            a.presence
                .cmp(&b.presence)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(contacts)
    }
}
