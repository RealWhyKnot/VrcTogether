use crate::{
    config::is_unsafe_text_char,
    links::{AvatarId, UserId},
    net::bounded,
};
use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState};
use reqwest::{Client, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    net::{Ipv4Addr, UdpSocket},
    path::Path,
    time::Duration,
};

pub const NO_OSC: &str = "Enable OSC in VRChat’s Action Menu and try again.";
pub const CHANGED: &str = "Your avatar changed. Choose its toggles again.";
pub const UNREADABLE: &str = "Couldn’t read this avatar. Wait for it to load and try again.";
const PREFIX: &str = "/avatar/parameters/";
const MAX_QUERY: usize = 4 * 1024 * 1024;
const MAX_LOCAL_AVATAR_DATA: u64 = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum ParamValue {
    Bool(bool),
    Int(i32),
    Float(f32),
}

impl ParamValue {
    pub fn matches_type(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Bool(_), Self::Bool(_))
                | (Self::Int(_), Self::Int(_))
                | (Self::Float(_), Self::Float(_))
        )
    }

    pub fn is_valid(self) -> bool {
        match self {
            Self::Bool(_) | Self::Int(_) => true,
            Self::Float(v) => v.is_finite(),
        }
    }

    pub fn approx_eq(self, other: Self) -> bool {
        match (self, other) {
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => (a - b).abs() < 0.002,
            _ => false,
        }
    }
}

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

    fn collect(
        &self,
        toggles: &mut BTreeMap<String, bool>,
        params: &mut BTreeMap<String, ParamValue>,
    ) -> Result<(), &'static str> {
        if self.access == Some(3)
            && let Some(name) = self
                .path
                .strip_prefix(PREFIX)
                .filter(|name| valid_toggle(name))
            && let Some(scalar) = self.scalar()
        {
            match self.kind.as_deref() {
                Some("T" | "F") => {
                    if let Some(value) = boolean(scalar)
                        && (toggles.len() >= 8192
                            || toggles.insert(name.into(), value).is_some()
                            || params.len() >= 8192
                            || params
                                .insert(name.into(), ParamValue::Bool(value))
                                .is_some())
                    {
                        return Err(UNREADABLE);
                    }
                }
                Some("i") => {
                    if let Some(value) = integer(scalar)
                        && (params.len() >= 8192
                            || params.insert(name.into(), ParamValue::Int(value)).is_some())
                    {
                        return Err(UNREADABLE);
                    }
                }
                Some("f") => {
                    if let Some(value) = float_val(scalar)
                        && (params.len() >= 8192
                            || params
                                .insert(name.into(), ParamValue::Float(value))
                                .is_some())
                    {
                        return Err(UNREADABLE);
                    }
                }
                _ => {}
            }
        }
        if let Some(children) = &self.children {
            for child in children.values() {
                child.collect(toggles, params)?;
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

fn integer(value: &Value) -> Option<i32> {
    if let Some(v) = value.as_i64() {
        return i32::try_from(v).ok();
    }
    if let Some(v) = value.as_u64() {
        return i32::try_from(v).ok();
    }
    None
}

fn float_val(value: &Value) -> Option<f32> {
    serde_json::from_value::<f32>(value.clone())
        .ok()
        .filter(|v| v.is_finite())
}

pub fn sanitize_param_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut in_space = false;
    let mut utf16 = [0u16; 2];
    for ch in name.chars() {
        if ch.is_whitespace() {
            if !in_space {
                out.push('_');
                in_space = true;
            }
            continue;
        }
        in_space = false;
        if ch.is_ascii() {
            out.push(ch);
        } else {
            for unit in ch.encode_utf16(&mut utf16) {
                use std::fmt::Write;
                let _ = write!(out, "\\u{unit:04x}");
            }
        }
    }
    out
}

fn is_numbered_vf(name: &str) -> bool {
    name.strip_prefix("VF").is_some_and(|rest| {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        digits > 0 && rest.as_bytes().get(digits) == Some(&b'_')
    })
}

pub fn is_noise_param(name: &str) -> bool {
    const SUFFIXES: &[&str] = &[
        "_IsGrabbed",
        "_IsPosed",
        "_IsAnimated",
        "_Angle",
        "_Stretch",
        "_Squish",
        "/Latched",
    ];
    const PREFIXES: &[&str] = &[
        "FT/v2/",
        "v2/",
        "VRCFaceBlend",
        "VF_",
        "VF ",
        "__AAO_",
        "GestureLeft",
        "GestureRight",
        "Velocity",
        "Angular",
        "Scale",
    ];
    matches!(
        name,
        "Upright" | "TrackingType" | "EyeLidLeft" | "EyeLidRight" | "VRMode"
    ) || is_numbered_vf(name)
        || SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
        || PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

pub fn local_avatar_params(
    log_dir: &Path,
    user: &UserId,
    avatar: &AvatarId,
) -> Option<Vec<String>> {
    #[derive(Deserialize)]
    struct SavedEntry {
        name: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct SavedData {
        #[serde(default)]
        animation_parameters: Vec<SavedEntry>,
    }
    let path = log_dir
        .join("LocalAvatarData")
        .join(user.as_str())
        .join(avatar.as_str());
    let file = File::open(path).ok()?;
    let mut raw = Vec::new();
    file.take(MAX_LOCAL_AVATAR_DATA + 1)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() > usize::try_from(MAX_LOCAL_AVATAR_DATA).ok()? {
        return None;
    }
    let parsed: SavedData = serde_json::from_slice(&raw).ok()?;
    let names: Vec<String> = parsed
        .animation_parameters
        .into_iter()
        .map(|entry| entry.name)
        .filter(|name| valid_toggle(name))
        .collect();
    (!names.is_empty()).then_some(names)
}

pub fn valid_toggle(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name == name.trim()
        && !name
            .chars()
            .any(|c| is_unsafe_text_char(c) || "*?[]{},".contains(c))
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
    pub params: BTreeMap<String, ParamValue>,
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
        let mut params = BTreeMap::new();
        if let Some(parameters) = parameters {
            if parameters.path != "/avatar/parameters" {
                return Err(UNREADABLE);
            }
            parameters.collect(&mut toggles, &mut params)?;
        }
        Ok(Snapshot {
            id,
            toggles,
            params,
        })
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

    pub fn set_param(
        &self,
        snapshot: &Snapshot,
        name: &str,
        value: ParamValue,
    ) -> Result<(), &'static str> {
        let Some(existing) = snapshot.params.get(name) else {
            return Err(CHANGED);
        };
        if !existing.matches_type(value) || !value.is_valid() || !valid_toggle(name) {
            return Err(CHANGED);
        }
        let mut bytes = Vec::with_capacity(PREFIX.len() + name.len() + 12);
        push_string(&mut bytes, &format!("{PREFIX}{name}"));
        match value {
            ParamValue::Bool(enabled) => push_string(&mut bytes, if enabled { ",T" } else { ",F" }),
            ParamValue::Int(v) => {
                push_string(&mut bytes, ",i");
                bytes.extend_from_slice(&v.to_be_bytes());
            }
            ParamValue::Float(v) => {
                push_string(&mut bytes, ",f");
                bytes.extend_from_slice(&v.to_be_bytes());
            }
        }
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
