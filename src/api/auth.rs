use super::{Account, Api, Failure};
use crate::config::is_unsafe_text_char;
use base64::Engine as _;
use reqwest::{StatusCode, header::AUTHORIZATION};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::time::{Instant, sleep, timeout_at};
use url::Url;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TwoFactorMethod {
    Totp,
    EmailOtp,
    Otp,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LoginOutcome {
    Connected(Account),
    TwoFactor(Vec<TwoFactorMethod>),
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

impl Api {
    pub async fn login(&self, username: &str, password: &str) -> Result<LoginOutcome, Failure> {
        let username = username.trim();
        if username.is_empty()
            || password.is_empty()
            || username.len() > 512
            || password.len() > 512
            || username.chars().any(is_unsafe_text_char)
        {
            return Err(Failure::Credentials);
        }
        let cfg = self.send(self.client.get(self.endpoint("config"))).await?;
        Self::success(&cfg)?;
        let raw_auth = format!(
            "{}:{}",
            encode_uri_component(username),
            encode_uri_component(password)
        );
        let encoded = base64::engine::general_purpose::STANDARD.encode(raw_auth);
        let req = self
            .client
            .get(self.endpoint("auth/user"))
            .header(AUTHORIZATION, format!("Basic {encoded}"));
        let res = self.send(req).await?;
        if res.status() == StatusCode::UNAUTHORIZED {
            let body: Option<serde_json::Value> = Self::json(res).await.ok();
            let message = body
                .as_ref()
                .and_then(|v| {
                    v.get("error")
                        .and_then(|e| e.get("message").and_then(serde_json::Value::as_str))
                        .or_else(|| v.get("message").and_then(serde_json::Value::as_str))
                })
                .unwrap_or_default();
            if message.to_ascii_lowercase().contains("check your email") {
                return Err(Failure::VerifyEmail);
            }
            return Err(Failure::Credentials);
        }
        Self::success(&res)?;
        let value: serde_json::Value = Self::json(res).await?;
        if !self.has_session() {
            return Err(Failure::Invalid);
        }
        if let Some(required) = value
            .get("requiresTwoFactorAuth")
            .and_then(serde_json::Value::as_array)
        {
            let mut has_email = false;
            let mut has_totp = false;
            let mut has_otp = false;
            for item in required {
                match item.as_str() {
                    Some("emailOtp") => has_email = true,
                    Some("totp") => has_totp = true,
                    Some("otp") => has_otp = true,
                    _ => {}
                }
            }
            let mut methods = Vec::new();
            if has_email {
                methods.push(TwoFactorMethod::EmailOtp);
            }
            if has_totp {
                methods.push(TwoFactorMethod::Totp);
            }
            if has_otp {
                methods.push(TwoFactorMethod::Otp);
            }
            if methods.is_empty() {
                return Err(Failure::Invalid);
            }
            return Ok(LoginOutcome::TwoFactor(methods));
        }
        let user: Account = serde_json::from_value(value).map_err(|_| Failure::Invalid)?;
        Ok(LoginOutcome::Connected(Self::clean_account(user)?))
    }

    pub async fn verify_two_factor(
        &self,
        method: TwoFactorMethod,
        code: &str,
    ) -> Result<Account, Failure> {
        let formatted = format_two_factor_code(method, code).ok_or(Failure::InvalidCode)?;
        let path = match method {
            TwoFactorMethod::Totp => "auth/twofactorauth/totp/verify",
            TwoFactorMethod::EmailOtp => "auth/twofactorauth/emailotp/verify",
            TwoFactorMethod::Otp => "auth/twofactorauth/otp/verify",
        };
        let req = self
            .client
            .post(self.endpoint(path))
            .json(&serde_json::json!({ "code": formatted }));
        let res = self.send(req).await?;
        if res.status() == StatusCode::BAD_REQUEST {
            return Err(Failure::InvalidCode);
        }
        Self::success(&res)?;
        #[derive(Deserialize)]
        struct VerifyReply {
            verified: bool,
        }
        let body: VerifyReply = Self::json(res).await?;
        if !body.verified {
            return Err(Failure::InvalidCode);
        }
        self.account().await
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
}

fn encode_uri_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let unescaped = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if unescaped {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    out
}

fn format_two_factor_code(method: TwoFactorMethod, raw: &str) -> Option<String> {
    match method {
        TwoFactorMethod::Totp | TwoFactorMethod::EmailOtp => {
            let digits: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
            ((6..=8).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
                .then_some(digits)
        }
        TwoFactorMethod::Otp => {
            let compact: String = raw
                .chars()
                .filter(|c| !c.is_whitespace() && *c != '-')
                .collect();
            (compact.len() == 8 && compact.bytes().all(|b| b.is_ascii_alphanumeric()))
                .then(|| format!("{}-{}", &compact[..4], &compact[4..]))
        }
    }
}
