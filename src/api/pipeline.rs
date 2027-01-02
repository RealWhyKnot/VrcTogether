use super::{Api, Presence};
use crate::{
    config::sanitize_text,
    links::{Launch, UserId},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::time::Duration;
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{Instant, MissedTickBehavior, interval_at, sleep, sleep_until, timeout},
};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{
        Message,
        client::IntoClientRequest,
        http::header::{HeaderValue, USER_AGENT},
    },
};
use url::Url;
use uuid::Uuid;
use zeroize::Zeroizing;

const MAX_FRAME: usize = 256 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const PING_INTERVAL: Duration = Duration::from_secs(30);
const READ_TIMEOUT: Duration = Duration::from_secs(75);
const STABLE_WINDOW: Duration = Duration::from_secs(30);
const BACKOFF_SECONDS: [u64; 5] = [2, 5, 15, 30, 60];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipelineEvent {
    Connected,
    Disconnected,
    AuthError,
    FriendPresence {
        id: UserId,
        name: Option<String>,
        presence: Presence,
        location: Option<Launch>,
        traveling: bool,
    },
    RequestInvite {
        id: Option<Uuid>,
        sender: UserId,
        sender_name: String,
    },
    InviteReceived {
        id: Option<Uuid>,
        sender: UserId,
        location: Launch,
    },
    QueueReady {
        location: Launch,
        world_name: Option<String>,
    },
}

pub struct Pipeline {
    task: JoinHandle<()>,
    rx: mpsc::Receiver<PipelineEvent>,
}

impl Pipeline {
    pub fn start(api: &Api) -> Option<Self> {
        Self::start_with_timing(api, PING_INTERVAL, READ_TIMEOUT)
    }

    pub fn start_with_timing(
        api: &Api,
        ping_interval: Duration,
        read_timeout: Duration,
    ) -> Option<Self> {
        let cookies = api.session_cookies()?;
        let url = build_url(api.origin(), &cookies.auth)?;
        let agent = api.agent().to_owned();
        let (tx, rx) = mpsc::channel(128);
        let task = tokio::spawn(run_loop(url, agent, tx, ping_interval, read_timeout));
        Some(Self { task, rx })
    }

    pub async fn recv(&mut self) -> Option<PipelineEvent> {
        self.rx.recv().await
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn build_url(origin: &Url, auth: &str) -> Option<Zeroizing<String>> {
    if auth.is_empty() || auth.len() > 2048 {
        return None;
    }
    let mut url = if origin.scheme() == "http" && origin.host_str() == Some("127.0.0.1") {
        let port = origin.port()?;
        Url::parse(&format!("ws://127.0.0.1:{port}/pipeline")).ok()?
    } else {
        Url::parse("wss://pipeline.vrchat.cloud/").ok()?
    };
    url.query_pairs_mut().append_pair("authToken", auth);
    Some(Zeroizing::new(url.into()))
}

async fn run_loop(
    url: Zeroizing<String>,
    agent: String,
    tx: mpsc::Sender<PipelineEvent>,
    ping_interval: Duration,
    read_timeout: Duration,
) {
    let mut attempt = 0usize;
    loop {
        let connected_at = Instant::now();
        let mut was_connected = false;
        let auth_failed = match connect_once(&url, &agent).await {
            Ok(mut socket) => {
                was_connected = true;
                if tx.send(PipelineEvent::Connected).await.is_err() {
                    return;
                }
                let mut auth_err = false;
                let mut ping = interval_at(Instant::now() + ping_interval, ping_interval);
                ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
                let mut deadline = Instant::now() + read_timeout;
                let send_limit = ping_interval.min(CONNECT_TIMEOUT);
                loop {
                    tokio::select! {
                        () = sleep_until(deadline) => break,
                        _ = ping.tick() => {
                            if !matches!(
                                timeout(send_limit, socket.send(Message::Ping(Default::default())))
                                    .await,
                                Ok(Ok(()))
                            ) {
                                break;
                            }
                        }
                        frame = socket.next() => {
                            let Some(Ok(msg)) = frame else {
                                break;
                            };
                            deadline = Instant::now() + read_timeout;
                            match msg {
                                Message::Text(text) => {
                                    if text.len() > MAX_FRAME {
                                        continue;
                                    }
                                    if let Some(event) = parse_frame(text.as_str()) {
                                        let is_auth = matches!(event, PipelineEvent::AuthError);
                                        if tx.send(event).await.is_err() {
                                            return;
                                        }
                                        if is_auth {
                                            auth_err = true;
                                            break;
                                        }
                                    }
                                }
                                Message::Close(_) => break,
                                Message::Ping(_)
                                | Message::Pong(_)
                                | Message::Binary(_)
                                | Message::Frame(_) => {}
                            }
                        }
                    }
                }
                auth_err
            }
            Err(is_auth) => is_auth,
        };
        if was_connected && tx.send(PipelineEvent::Disconnected).await.is_err() {
            return;
        }
        if auth_failed {
            if !was_connected {
                let _ = tx.send(PipelineEvent::AuthError).await;
            }
            return;
        }
        if was_connected && connected_at.elapsed() >= STABLE_WINDOW {
            attempt = 0;
        }
        let delay = BACKOFF_SECONDS[attempt.min(BACKOFF_SECONDS.len() - 1)];
        attempt = attempt.saturating_add(1);
        sleep(Duration::from_secs(delay)).await;
    }
}

async fn connect_once(
    url: &Zeroizing<String>,
    agent: &str,
) -> Result<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    bool,
> {
    let mut request = url.as_str().into_client_request().map_err(|_| false)?;
    if let Ok(value) = HeaderValue::from_str(agent) {
        request.headers_mut().insert(USER_AGENT, value);
    }
    match timeout(CONNECT_TIMEOUT, connect_async(request)).await {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(resp)))
            if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 =>
        {
            Err(true)
        }
        _ => Err(false),
    }
}

pub fn parse_frame(raw: &str) -> Option<PipelineEvent> {
    let envelope: Value = serde_json::from_str(raw).ok()?;
    if let Some(err) = envelope.get("err").and_then(Value::as_str) {
        let lower = err.to_ascii_lowercase();
        if lower.contains("auth")
            || lower.contains("token")
            || lower.contains("401")
            || lower.contains("unauthorized")
        {
            return Some(PipelineEvent::AuthError);
        }
        return None;
    }
    let kind = envelope.get("type").and_then(Value::as_str)?;
    let content = decode_content(envelope.get("content")?)?;
    match kind {
        "friend-online" | "friend-location" | "friend-active" | "friend-offline"
        | "friend-update" => parse_friend_event(kind, &content),
        "notification" => parse_notification(&content),
        "instance-queue-ready" => parse_queue_ready(&content),
        _ => None,
    }
}

fn decode_content(value: &Value) -> Option<Value> {
    match value {
        Value::String(text) => {
            if text.len() > MAX_FRAME {
                return None;
            }
            serde_json::from_str(text).ok()
        }
        Value::Object(_) => Some(value.clone()),
        _ => None,
    }
}

fn parse_friend_event(kind: &str, content: &Value) -> Option<PipelineEvent> {
    let user_obj = content.get("user");
    let raw_id = content
        .get("userId")
        .and_then(Value::as_str)
        .or_else(|| user_obj.and_then(|u| u.get("id")).and_then(Value::as_str))?;
    let id = UserId::parse(raw_id).ok()?;
    let name = user_obj
        .and_then(|u| u.get("displayName"))
        .and_then(Value::as_str)
        .map(|s| sanitize_text(s, 80))
        .filter(|s| !s.is_empty());

    if kind == "friend-offline" {
        return Some(PipelineEvent::FriendPresence {
            id,
            name,
            presence: Presence::Offline,
            location: None,
            traveling: false,
        });
    }
    if kind == "friend-active" {
        return Some(PipelineEvent::FriendPresence {
            id,
            name,
            presence: Presence::Web,
            location: None,
            traveling: false,
        });
    }

    let loc_str = content
        .get("location")
        .and_then(Value::as_str)
        .or_else(|| {
            user_obj
                .and_then(|u| u.get("location"))
                .and_then(Value::as_str)
        })
        .map(str::trim)
        .unwrap_or("");
    let travel_str = content
        .get("travelingToLocation")
        .and_then(Value::as_str)
        .or_else(|| {
            user_obj
                .and_then(|u| u.get("travelingToLocation"))
                .and_then(Value::as_str)
        })
        .map(str::trim)
        .unwrap_or("");
    let state_str = user_obj
        .and_then(|u| u.get("state"))
        .and_then(Value::as_str)
        .unwrap_or("");

    let traveling = loc_str.eq_ignore_ascii_case("traveling") || !travel_str.is_empty();
    let presence = if state_str.eq_ignore_ascii_case("offline")
        || (kind == "friend-update" && loc_str.eq_ignore_ascii_case("offline"))
    {
        Presence::Offline
    } else if (!loc_str.is_empty() && !loc_str.eq_ignore_ascii_case("offline"))
        || kind == "friend-online"
        || kind == "friend-location"
    {
        Presence::InWorld
    } else {
        Presence::Web
    };
    let location = if presence == Presence::Offline {
        None
    } else {
        Launch::from_location(loc_str).or_else(|| Launch::from_location(travel_str))
    };
    Some(PipelineEvent::FriendPresence {
        id,
        name,
        presence,
        location,
        traveling,
    })
}

fn parse_notification(content: &Value) -> Option<PipelineEvent> {
    let notif_type = content.get("type").and_then(Value::as_str)?;
    let sender = UserId::parse(content.get("senderUserId").and_then(Value::as_str)?).ok()?;
    let id = content
        .get("id")
        .and_then(Value::as_str)
        .and_then(|raw| raw.strip_prefix("not_").or(Some(raw)))
        .and_then(|raw| Uuid::try_parse(raw).ok());
    match notif_type {
        "requestInvite" => {
            let sender_name = content
                .get("senderUsername")
                .and_then(Value::as_str)
                .map(|s| sanitize_text(s, 80))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Your friend".into());
            Some(PipelineEvent::RequestInvite {
                id,
                sender,
                sender_name,
            })
        }
        "invite" => {
            let details = content.get("details")?;
            let world_id = details.get("worldId").and_then(Value::as_str)?;
            let location = Launch::from_location(world_id)?;
            Some(PipelineEvent::InviteReceived {
                id,
                sender,
                location,
            })
        }
        _ => None,
    }
}

fn parse_queue_ready(content: &Value) -> Option<PipelineEvent> {
    let raw_loc = content
        .get("instanceLocation")
        .or_else(|| content.get("location"))
        .and_then(Value::as_str)?;
    let location = Launch::from_location(raw_loc.trim())?;
    let world_name = content
        .get("worldName")
        .and_then(Value::as_str)
        .map(|s| sanitize_text(s, 120))
        .filter(|s| !s.is_empty());
    Some(PipelineEvent::QueueReady {
        location,
        world_name,
    })
}
