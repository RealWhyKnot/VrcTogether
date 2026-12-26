use crate::{config::is_unsafe_text_char, links::AvatarId, net::bounded};
use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState};
use reqwest::{Client, redirect::Policy};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, UdpSocket},
    time::Duration,
};

pub const NO_OSC: &str = "Enable OSC in VRChat’s Action Menu and try again.";
pub const CHANGED: &str = "Your avatar changed. Choose its toggles again.";
const UNREADABLE: &str = "Couldn’t read this avatar. Wait for it to load and try again.";
const PREFIX: &str = "/avatar/parameters/";
const MAX_QUERY: usize = 4 * 1024 * 1024;

#[derive(Default)]
pub struct Discovery {
    name: String,
    query: Option<u16>,
    udp: Option<u16>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pid: u32,
    query: u16,
    udp: u16,
}

impl Discovery {
    pub(crate) fn advertise(&mut self, value: &str) {
        let Some((name, rest)) = value.split_once(" of type ") else {
            return;
        };
        let Some((kind, port)) = rest.trim_end().split_once(" on ") else {
            return;
        };
        let Ok(port) = port.parse::<u16>() else {
            return;
        };
        if port < 1024
            || name.is_empty()
            || name.len() > 64
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            || !matches!(kind, "OSCQuery" | "OSC")
        {
            return;
        }
        if name != self.name {
            *self = Self {
                name: name.into(),
                ..Self::default()
            };
        }
        if kind == "OSCQuery" {
            self.query = Some(port);
        } else {
            self.udp = Some(port);
        }
    }

    pub fn endpoint(&self, pid: u32) -> Option<Endpoint> {
        Some(Endpoint {
            pid,
            query: self.query?,
            udp: self.udp?,
        })
    }
}

impl Endpoint {
    async fn verify(self) -> Result<(), &'static str> {
        let scan = tokio::task::spawn_blocking(move || {
            let entries = netstat2::iterate_sockets_info(
                AddressFamilyFlags::IPV4,
                ProtocolFlags::TCP | ProtocolFlags::UDP,
            )
            .map_err(|_| NO_OSC)?;
            let mut query = false;
            let mut udp = false;
            for entry in entries {
                let socket = entry.map_err(|_| NO_OSC)?;
                if !socket.local_addr().is_unspecified()
                    && socket.local_addr() != Ipv4Addr::LOCALHOST
                {
                    continue;
                }
                let bound = match socket.protocol_socket_info {
                    ProtocolSocketInfo::Tcp(tcp)
                        if tcp.local_port == self.query && tcp.state == TcpState::Listen =>
                    {
                        &mut query
                    }
                    ProtocolSocketInfo::Udp(addr) if addr.local_port == self.udp => &mut udp,
                    _ => continue,
                };
                if socket.associated_pids != [self.pid] {
                    return Err(NO_OSC);
                }
                *bound = true;
            }
            (udp && query).then_some(()).ok_or(NO_OSC)
        });
        tokio::time::timeout(Duration::from_secs(1), scan)
            .await
            .map_err(|_| NO_OSC)?
            .map_err(|_| NO_OSC)?
    }
}

#[derive(Deserialize)]
struct Node {
    #[serde(rename = "FULL_PATH", default)]
    path: String,
    #[serde(rename = "CONTENTS")]
    children: Option<BTreeMap<String, Self>>,
    #[serde(rename = "TYPE")]
    kind: Option<String>,
    #[serde(rename = "ACCESS")]
    access: Option<u8>,
    #[serde(rename = "VALUE")]
    value: Option<Vec<Value>>,
}

impl Node {
    fn scalar(&self) -> Option<&Value> {
        let [value] = self.value.as_deref()? else {
            return None;
        };
        Some(value)
    }

    fn avatar_id(&self) -> Option<AvatarId> {
        if self.path != "/avatar/change" {
            return None;
        }
        AvatarId::parse(self.scalar()?.as_str()?)
    }

    fn collect(&self, values: &mut BTreeMap<String, bool>) -> Result<(), &'static str> {
        if self.access == Some(3)
            && matches!(self.kind.as_deref(), Some("T" | "F"))
            && let Some(name) = self
                .path
                .strip_prefix(PREFIX)
                .filter(|name| valid_toggle(name))
            && let Some(value) = self.scalar().and_then(boolean)
            && (values.len() >= 8192 || values.insert(name.into(), value).is_some())
        {
            return Err(UNREADABLE);
        }
        if let Some(children) = &self.children {
            for child in children.values() {
                child.collect(values)?;
            }
        }
        Ok(())
    }
}

fn boolean(value: &Value) -> Option<bool> {
    match value.as_bool() {
        Some(v) => Some(v),
        None => match value.as_u64()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
    }
}

pub fn valid_toggle(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name == name.trim()
        && !name
            .chars()
            .any(|c| is_unsafe_text_char(c) || "*?[]{}#,".contains(c))
        && name.split('\\').skip(1).all(|tail| {
            tail.starts_with('/')
                || tail
                    .strip_prefix('u')
                    .and_then(|s| s.as_bytes().get(..4))
                    .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
        })
        && !name.split('/').any(|part| matches!(part, "" | "." | ".."))
        && !matches!(
            name,
            "IsLocal"
                | "Grounded"
                | "Seated"
                | "AFK"
                | "MuteSelf"
                | "InStation"
                | "Earmuffs"
                | "IsOnFriendsList"
                | "IsAnimatorEnabled"
                | "PreviewMode"
                | "ScaleModified"
                | "VRMode"
                | "Jump"
                | "VRCEmote"
                | "Viseme"
                | "Voice"
        )
}

#[derive(Clone)]
pub struct Snapshot {
    pub id: AvatarId,
    pub toggles: BTreeMap<String, bool>,
}

pub struct Device {
    endpoint: Endpoint,
    client: Client,
    socket: UdpSocket,
}

impl Device {
    pub async fn connect(endpoint: Endpoint) -> Result<Self, &'static str> {
        endpoint.verify().await?;
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .http1_only()
            .connect_timeout(Duration::from_millis(500))
            .timeout(Duration::from_millis(1500))
            .build()
            .map_err(|_| NO_OSC)?;
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| NO_OSC)?;
        socket.set_nonblocking(true).map_err(|_| NO_OSC)?;
        socket
            .connect((Ipv4Addr::LOCALHOST, endpoint.udp))
            .map_err(|_| NO_OSC)?;
        Ok(Self {
            endpoint,
            client,
            socket,
        })
    }

    async fn query(&self, node: &str) -> Result<Node, &'static str> {
        let url = format!("http://127.0.0.1:{}/avatar{node}", self.endpoint.query);
        let response = self.client.get(url).send().await.map_err(|_| NO_OSC)?;
        if !response.status().is_success() {
            return Err(UNREADABLE);
        }
        let data = bounded(response, MAX_QUERY).await.map_err(|_| UNREADABLE)?;
        serde_json::from_slice(&data).map_err(|_| UNREADABLE)
    }

    async fn current(&self) -> Result<AvatarId, &'static str> {
        self.query("/change").await?.avatar_id().ok_or(UNREADABLE)
    }

    pub async fn snapshot(&self) -> Result<Snapshot, &'static str> {
        let (id, parameters) = match self.query("").await {
            Ok(avatar) if avatar.path == "/avatar" => {
                let mut nodes = avatar.children.ok_or(UNREADABLE)?;
                let id = nodes
                    .get("change")
                    .and_then(Node::avatar_id)
                    .ok_or(UNREADABLE)?;
                (id, nodes.remove("parameters"))
            }
            Err(UNREADABLE) => {
                let id = self.current().await?;
                let parameters = self.query("/parameters").await?;
                if id != self.current().await? {
                    return Err(CHANGED);
                }
                (id, Some(parameters))
            }
            Err(message) => return Err(message),
            _ => return Err(UNREADABLE),
        };
        let mut toggles = BTreeMap::new();
        if let Some(parameters) = parameters {
            if parameters.path != "/avatar/parameters" {
                return Err(UNREADABLE);
            }
            parameters.collect(&mut toggles)?;
        }
        Ok(Snapshot { id, toggles })
    }

    pub async fn check(&self, avatar: &AvatarId) -> Result<(), &'static str> {
        self.endpoint.verify().await?;
        (self.current().await? == *avatar)
            .then_some(())
            .ok_or(CHANGED)
    }

    pub fn set(&self, snapshot: &Snapshot, name: &str, enabled: bool) -> Result<(), &'static str> {
        if !snapshot.toggles.contains_key(name) || !valid_toggle(name) {
            return Err(CHANGED);
        }
        let mut bytes = Vec::with_capacity(PREFIX.len() + name.len() + 8);
        push_string(&mut bytes, &format!("{PREFIX}{name}"));
        push_string(&mut bytes, if enabled { ",T" } else { ",F" });
        self.send(&bytes)
    }

    pub fn wear(&self, id: &AvatarId) -> Result<(), &'static str> {
        let mut bytes = Vec::with_capacity(64);
        push_string(&mut bytes, "/avatar/change");
        push_string(&mut bytes, ",s");
        push_string(&mut bytes, id.as_str());
        self.send(&bytes)
    }

    fn send(&self, bytes: &[u8]) -> Result<(), &'static str> {
        (self.socket.send(bytes).ok() == Some(bytes.len()))
            .then_some(())
            .ok_or(NO_OSC)
    }
}

fn push_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(value.as_bytes());
    bytes.resize((bytes.len() + 1).next_multiple_of(4), 0);
}
