use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{SinkExt, StreamExt};
use sha2::{Digest, Sha256};
use snow::{Builder, TransportState};
use std::time::Duration;
use tokio::{
    net::TcpStream,
    time::{Instant, sleep_until, timeout, timeout_at},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Bytes, Error, Message, protocol::WebSocketConfig},
};
use zeroize::Zeroizing;

const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";
const PAIRING: &str = "Couldn’t verify your friend. Create a new invite.";
const BUSY: &str = "Too many connection attempts. Wait a moment and try again.";
const NETWORK: &str = "Can’t reach the relay. Check your connection.";
const CLOSED: &str = "The connection ended. Use a new invite to reconnect.";
const INVALID: &str = "Paste the complete invite from VRC Together.";
const MAX_RECORD: usize = 32_768;
const MAX_DATA: usize = 8 * 1024 * 1024;
const WRITE: Duration = Duration::from_secs(3);
pub(super) const EXPIRED: &str = "This invite expired or was already used.";
pub(super) const TIMEOUT: &str = "The session ended after one hour.";
pub(super) const WAIT: Duration = Duration::from_secs(300);

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
type Result<Value> = std::result::Result<Value, &'static str>;

pub(super) struct Invite {
    key: Zeroizing<[u8; 32]>,
    socket: Socket,
}

pub(super) struct Channel {
    pub number: String,
    pub can_remember: bool,
    socket: Socket,
    transport: TransportState,
    incoming: Vec<u8>,
    next: Instant,
    frame_next: Instant,
    last_received: Instant,
}

async fn send(socket: &mut Socket, bytes: Vec<u8>) -> Result<()> {
    timeout(WRITE, socket.send(Message::binary(bytes)))
        .await
        .map_err(|_| CLOSED)?
        .map_err(|_| CLOSED)
}

async fn read(socket: &mut Socket) -> Result<Bytes> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Binary(bytes))) => return Ok(bytes),
            Some(Ok(Message::Ping(_))) => {
                timeout(WRITE, socket.flush())
                    .await
                    .map_err(|_| CLOSED)?
                    .map_err(|_| CLOSED)?;
            }
            _ => return Err(CLOSED),
        }
    }
}

impl Invite {
    pub(super) async fn create(relay: &str) -> Result<Self> {
        let mut key = Zeroizing::new([0; 32]);
        getrandom::fill(key.as_mut()).map_err(|_| PAIRING)?;
        let mut invite = Self::connect(relay, key, 1).await?;
        if timeout(WRITE, read(&mut invite.socket))
            .await
            .map_err(|_| NETWORK)??
            .as_ref()
            != [1]
        {
            return Err(NETWORK);
        }
        Ok(invite)
    }

    pub(super) fn code(&self) -> String {
        format!("vt1-{}", URL_SAFE_NO_PAD.encode(self.key.as_ref()))
    }

    pub(super) async fn join(relay: &str, text: &str, remember: bool) -> Result<Channel> {
        let encoded = text
            .trim()
            .strip_prefix("vt1-")
            .filter(|s| s.len() == 43)
            .ok_or(INVALID)?;
        let mut key = Zeroizing::new([0; 32]);
        if URL_SAFE_NO_PAD
            .decode_slice(encoded, key.as_mut())
            .map_err(|_| INVALID)?
            != 32
        {
            return Err(INVALID);
        }
        Self::connect(relay, key, 2)
            .await?
            .pair(false, remember)
            .await
    }

    pub(super) async fn resume(relay: &str, key: [u8; 32], owner: bool) -> Result<Channel> {
        let mut invite =
            Self::connect(relay, Zeroizing::new(key), if owner { 3 } else { 4 }).await?;
        let response = timeout(WAIT + WRITE, async {
            let first = read(&mut invite.socket).await?;
            if first.as_ref() == [1] {
                read(&mut invite.socket).await
            } else {
                Ok(first)
            }
        })
        .await
        .map_err(|_| CLOSED)??;
        if response.as_ref() != [2] {
            return Err(PAIRING);
        }
        timeout(Duration::from_secs(10), invite.handshake(owner, false))
            .await
            .map_err(|_| PAIRING)?
    }

    async fn connect(relay: &str, key: Zeroizing<[u8; 32]>, role: u8) -> Result<Self> {
        let config = WebSocketConfig::default()
            .read_buffer_size(2048)
            .write_buffer_size(0)
            .max_write_buffer_size(MAX_RECORD * 2)
            .max_frame_size(Some(MAX_RECORD + 16))
            .max_message_size(Some(MAX_RECORD + 16));
        let (mut socket, _) = timeout(
            Duration::from_secs(10),
            connect_async_with_config(relay, Some(config), true),
        )
        .await
        .map_err(|_| NETWORK)?
        .map_err(|error| match error {
            Error::Http(response) if response.status().as_u16() == 429 => BUSY,
            _ => NETWORK,
        })?;
        let mut hello = vec![1, role];
        hello.extend_from_slice(&Sha256::digest(key.as_ref()));
        send(&mut socket, hello).await?;
        Ok(Self { key, socket })
    }

    pub(super) async fn pair(mut self, owner: bool, remember: bool) -> Result<Channel> {
        let wait = if owner { WAIT } else { Duration::from_secs(10) };
        let response = timeout(wait, read(&mut self.socket))
            .await
            .map_err(|_| EXPIRED)?
            .map_err(|_| EXPIRED)?;
        if response.as_ref() != [2] {
            return Err(PAIRING);
        }
        timeout(Duration::from_secs(10), self.handshake(owner, remember))
            .await
            .map_err(|_| PAIRING)?
    }

    async fn handshake(mut self, owner: bool, remember: bool) -> Result<Channel> {
        let builder = Builder::new(PATTERN.parse().map_err(|_| PAIRING)?)
            .prologue(b"vrctogether/1")
            .map_err(|_| PAIRING)?
            .psk(0, &self.key)
            .map_err(|_| PAIRING)?;
        let mut state = if owner {
            builder.build_responder()
        } else {
            builder.build_initiator()
        }
        .map_err(|_| PAIRING)?;
        let mut buffer = [0u8; 48];
        for write in [!owner, owner] {
            if write {
                let len = state.write_message(&[], &mut buffer).map_err(|_| PAIRING)?;
                send(&mut self.socket, buffer[..len].to_vec()).await?;
            } else {
                let frame = read(&mut self.socket).await?;
                if frame.len() != 48
                    || state
                        .read_message(&frame, &mut buffer)
                        .map_err(|_| PAIRING)?
                        != 0
                {
                    return Err(PAIRING);
                }
            }
        }
        let digits = u32::from_be_bytes(
            state.get_handshake_hash()[..4]
                .try_into()
                .map_err(|_| PAIRING)?,
        ) % 1_000_000;
        let mut channel = Channel {
            number: format!("{digits:06}"),
            can_remember: remember,
            socket: self.socket,
            transport: state.into_transport_mode().map_err(|_| PAIRING)?,
            incoming: Vec::new(),
            next: Instant::now(),
            frame_next: Instant::now(),
            last_received: Instant::now(),
        };
        if owner {
            channel.can_remember = match channel.receive().await?.as_slice() {
                [1] => false,
                [2] => true,
                _ => return Err(PAIRING),
            };
        } else {
            channel.send(&[if remember { 2 } else { 1 }]).await?;
        }
        Ok(channel)
    }
}

impl Channel {
    pub(super) async fn send(&mut self, data: &[u8]) -> Result<()> {
        if data.is_empty() || data.len() > MAX_RECORD {
            return Err(CLOSED);
        }
        let burst = Duration::from_millis(1200);
        let now = Instant::now();
        if self.frame_next > now + burst {
            sleep_until(self.frame_next - burst).await;
        }
        self.frame_next = self.frame_next.max(Instant::now()) + Duration::from_millis(54);
        let mut sealed = vec![0; data.len() + 16];
        self.transport
            .write_message(data, &mut sealed)
            .map_err(|_| CLOSED)?;
        send(&mut self.socket, sealed).await
    }

    pub(super) async fn receive(&mut self) -> Result<Vec<u8>> {
        let limit = self.last_received + Duration::from_secs(25);
        let frame = timeout_at(limit, read(&mut self.socket))
            .await
            .map_err(|_| CLOSED)??;
        if Instant::now() >= limit || frame.len() < 17 {
            return Err(CLOSED);
        }
        let mut plain = vec![0; frame.len() - 16];
        self.transport
            .read_message(&frame, &mut plain)
            .map_err(|_| CLOSED)?;
        self.last_received = Instant::now();
        Ok(plain)
    }

    pub(super) async fn publish(&mut self, data: &[u8]) -> Result<()> {
        if data.len() > MAX_DATA {
            return Err("Too much avatar data. Share fewer toggles.");
        }
        let mut chunks = data.chunks(MAX_RECORD - 1).peekable();
        while let Some(chunk) = chunks.next() {
            let now = Instant::now();
            if self.next > now + Duration::from_secs(2) {
                sleep_until(self.next - Duration::from_secs(2)).await;
            }
            self.next = self.next.max(now) + Duration::from_micros((chunk.len() as u64 + 17) * 3);
            let mut record = Vec::with_capacity(chunk.len() + 1);
            record.push(u8::from(chunks.peek().is_none()));
            record.extend_from_slice(chunk);
            self.send(&record).await?;
        }
        Ok(())
    }

    pub(super) async fn message(&mut self) -> Result<Option<Vec<u8>>> {
        let bytes = self.receive().await?;
        match bytes.as_slice() {
            [0] => Ok(None),
            [last @ (0 | 1), chunk @ ..]
                if !chunk.is_empty() && self.incoming.len() + chunk.len() <= MAX_DATA =>
            {
                self.incoming.extend_from_slice(chunk);
                Ok((*last == 1).then(|| std::mem::take(&mut self.incoming)))
            }
            _ => Err(CLOSED),
        }
    }
}
