mod auth;
mod avatars;
pub mod pipeline;

pub use auth::{Approval, Device, LoginOutcome, TwoFactorMethod};
pub use avatars::{Avatar, Library, MAX_AVATARS};
pub use pipeline::{Pipeline, PipelineEvent};

use crate::{
    config::{is_unsafe_text_char, sanitize_text},
    links::{Launch, UserId},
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
use std::{
    collections::BTreeSet,
    fmt,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::time::sleep;
use url::Url;
use zeroize::{Zeroize, Zeroizing};

pub const ORIGIN: &str = "https://api.vrchat.cloud/api/1/";
const RESPONSE_LIMIT: usize = 2 * 1024 * 1024;
const FRIENDS_PAGE_SIZE: usize = 100;
const MAX_CONTACTS: usize = 500;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Network,
    Timeout,
    RateLimited(u64),
    Credentials,
    VerifyEmail,
    InvalidCode,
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
            Self::Credentials => "Invalid username, email, or password.".into(),
            Self::VerifyEmail => "Check your email to confirm this sign-in, then try again.".into(),
            Self::InvalidCode => "That verification code didn’t work. Try again.".into(),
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

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionCookies {
    pub auth: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub two_factor_auth: Option<String>,
}

impl fmt::Debug for SessionCookies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionCookies")
            .field("auth", &"[redacted]")
            .field(
                "two_factor_auth",
                &self.two_factor_auth.as_ref().map(|_| "[redacted]"),
            )
            .finish()
    }
}

impl Drop for SessionCookies {
    fn drop(&mut self) {
        self.auth.zeroize();
        if let Some(tfa) = &mut self.two_factor_auth {
            tfa.zeroize();
        }
    }
}

fn valid_cookie_value(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 2048
        && value.bytes().all(|b| b > 0x20 && b < 0x7f && b != b';')
}

impl SessionCookies {
    pub fn valid(&self) -> bool {
        valid_cookie_value(&self.auth)
            && self
                .two_factor_auth
                .as_deref()
                .is_none_or(valid_cookie_value)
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendSnapshot {
    pub contact: Contact,
    pub location: Option<Launch>,
    pub traveling: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceInfo {
    pub users: u32,
    pub capacity: u32,
    pub region: String,
}

#[derive(Clone)]
pub struct Api {
    pub(super) client: Client,
    origin: Url,
    jar: Arc<Jar>,
    agent: String,
    next_avatar_request: Arc<Mutex<Option<Instant>>>,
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
            .cookie_provider(Arc::clone(&jar))
            .redirect(Policy::none())
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(7))
            .build()
            .map_err(|_| Failure::Network)?;
        Ok(Self {
            client,
            origin,
            jar,
            agent: agent.to_owned(),
            next_avatar_request: Arc::default(),
        })
    }

    pub fn with_session(
        origin: &str,
        agent: &str,
        cookies: &SessionCookies,
    ) -> Result<Self, Failure> {
        if !cookies.valid() {
            return Err(Failure::Invalid);
        }
        let api = Self::new(origin, agent)?;
        let secure = if api.origin.scheme() == "https" {
            "; Secure"
        } else {
            ""
        };
        let auth_cookie =
            Zeroizing::new(format!("auth={}; Path=/; HttpOnly{secure}", cookies.auth));
        api.jar.add_cookie_str(&auth_cookie, &api.origin);
        if let Some(tfa) = &cookies.two_factor_auth {
            let tfa_cookie =
                Zeroizing::new(format!("twoFactorAuth={tfa}; Path=/; HttpOnly{secure}"));
            api.jar.add_cookie_str(&tfa_cookie, &api.origin);
        }
        if !api.has_session() {
            return Err(Failure::Invalid);
        }
        Ok(api)
    }

    pub fn session_cookies(&self) -> Option<SessionCookies> {
        let cookies = self.jar.cookies(&self.origin)?;
        let header = cookies.to_str().ok()?;
        let mut auth = None;
        let mut two_factor_auth = None;
        for part in header.split(';') {
            let pair = part.trim();
            if let Some(value) = pair.strip_prefix("auth=") {
                if valid_cookie_value(value) {
                    auth = Some(value.to_owned());
                }
            } else if let Some(value) = pair.strip_prefix("twoFactorAuth=")
                && valid_cookie_value(value)
            {
                two_factor_auth = Some(value.to_owned());
            }
        }
        auth.map(|auth| SessionCookies {
            auth,
            two_factor_auth,
        })
    }

    pub fn has_session(&self) -> bool {
        self.session_cookies().is_some()
    }

    pub(super) fn endpoint(&self, path: &str) -> String {
        format!("{}{path}", self.origin)
    }

    pub(super) async fn send(&self, req: RequestBuilder) -> Result<Response, Failure> {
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

    pub(super) fn success(reply: &Response) -> Result<(), Failure> {
        match reply.status().as_u16() {
            200..300 => Ok(()),
            401 => Err(Failure::Expired),
            403 => Err(Failure::Forbidden),
            code => Err(Failure::Http(code)),
        }
    }

    pub(super) async fn json<Body: DeserializeOwned>(reply: Response) -> Result<Body, Failure> {
        let data = bounded(reply, RESPONSE_LIMIT)
            .await
            .map_err(|_| Failure::Invalid)?;
        serde_json::from_slice(&data).map_err(|_| Failure::Invalid)
    }

    pub fn clean_account(mut user: Account) -> Result<Account, Failure> {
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

    pub async fn account(&self) -> Result<Account, Failure> {
        let res = self
            .send(self.client.get(self.endpoint("auth/user")))
            .await?;
        Self::success(&res)?;
        let value: serde_json::Value = Self::json(res).await?;
        if value.get("requiresTwoFactorAuth").is_some() {
            return Err(Failure::Expired);
        }
        let user: Account = serde_json::from_value(value).map_err(|_| Failure::Invalid)?;
        Self::clean_account(user)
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

    pub fn agent(&self) -> &str {
        &self.agent
    }

    pub fn origin(&self) -> &Url {
        &self.origin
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
        self.send_invite(id, room).await
    }

    pub async fn send_invite(&self, id: &UserId, room: &Room) -> Result<Invite, Failure> {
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

    pub async fn request_invite(&self, id: &UserId) -> Result<(), Failure> {
        let body = serde_json::json!({});
        let req = self
            .client
            .post(self.endpoint(&format!("requestInvite/{}", id.as_str())))
            .json(&body);
        let reply = self.send(req).await?;
        Self::success(&reply)?;
        Ok(())
    }

    pub async fn instance_info(&self, launch: &Launch) -> Result<InstanceInfo, Failure> {
        #[derive(Deserialize)]
        struct RawInstance {
            n_users: Option<u32>,
            capacity: Option<u32>,
            region: Option<String>,
        }
        let path = format!("instances/{}", launch.location());
        let reply = self.send(self.client.get(self.endpoint(&path))).await?;
        Self::success(&reply)?;
        let raw: RawInstance = Self::json(reply).await?;
        let region = raw
            .region
            .as_deref()
            .map(|r| sanitize_text(r, 12).to_ascii_uppercase())
            .unwrap_or_default();
        Ok(InstanceInfo {
            users: raw.n_users.unwrap_or(0),
            capacity: raw.capacity.unwrap_or(0),
            region,
        })
    }

    pub async fn friends(&self) -> Result<Vec<Contact>, Failure> {
        Ok(self
            .friends_with_presence()
            .await?
            .into_iter()
            .map(|entry| entry.contact)
            .collect())
    }

    pub async fn friends_with_presence(&self) -> Result<Vec<FriendSnapshot>, Failure> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawFriend {
            id: String,
            display_name: Option<String>,
            state: Option<String>,
            location: Option<String>,
            traveling_to_location: Option<String>,
        }
        let mut snapshots = Vec::new();
        let mut seen = BTreeSet::new();
        let mut requests = 0usize;
        for (offline, max_pages) in [(false, 3usize), (true, 2usize)] {
            for page in 0..max_pages {
                if snapshots.len() >= MAX_CONTACTS {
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
                    if snapshots.len() >= MAX_CONTACTS {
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
                    let loc = raw.location.as_deref().map(str::trim).unwrap_or("");
                    let traveling = loc.eq_ignore_ascii_case("traveling");
                    let presence = if offline
                        || raw
                            .state
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case("offline"))
                    {
                        Presence::Offline
                    } else if !loc.is_empty() && !loc.eq_ignore_ascii_case("offline") {
                        Presence::InWorld
                    } else {
                        Presence::Web
                    };
                    let location = if presence == Presence::Offline {
                        None
                    } else {
                        Launch::from_location(loc).or_else(|| {
                            raw.traveling_to_location
                                .as_deref()
                                .and_then(|s| Launch::from_location(s.trim()))
                        })
                    };
                    snapshots.push(FriendSnapshot {
                        contact: Contact { id, name, presence },
                        location,
                        traveling,
                    });
                }
                if count < FRIENDS_PAGE_SIZE {
                    break;
                }
            }
        }
        snapshots.sort_by(|a, b| {
            a.contact
                .presence
                .cmp(&b.contact.presence)
                .then_with(|| {
                    a.contact
                        .name
                        .to_lowercase()
                        .cmp(&b.contact.name.to_lowercase())
                })
                .then_with(|| a.contact.id.cmp(&b.contact.id))
        });
        Ok(snapshots)
    }
}
