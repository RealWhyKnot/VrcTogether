use super::{job::Job, platform};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::Instant;
use url::Url;
use vrctogether::{
    api::{
        Account, Api, Approval, Device, Failure, LoginOutcome, ORIGIN, SessionCookies,
        TwoFactorMethod,
    },
    sealed,
};

const BROWSER_ERROR: &str = "Can’t open your browser. Scan the QR code with your phone.";
const SESSION_PURPOSE: &[u8] = b"app.vrctogether.desktop/vrchat-session/1";
const SESSION_LIMIT: usize = 64 * 1024;
const VERIFY_REFRESH_INTERVAL: Duration = Duration::from_secs(10 * 60);
const SAVE_SESSION_ERROR: &str = "Couldn’t save your VRChat session on this PC.";
type LoginResult = Result<Step, Failure>;

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SavedSession {
    account: Account,
    cookies: SessionCookies,
}

enum Load {
    None,
    Found(SavedSession),
    Invalid,
    IoError,
}

struct SessionStore {
    path: PathBuf,
}

impl SessionStore {
    fn new(dir: &Path) -> Self {
        Self {
            path: dir.join("session.bin"),
        }
    }

    fn load(&self) -> Load {
        let marker = self.path.with_extension("revoked");
        if marker.try_exists().unwrap_or(true) {
            let _ = sealed::remove_or_revoke(&self.path);
            return Load::None;
        }
        match sealed::unseal::<SavedSession>(&self.path, SESSION_PURPOSE, SESSION_LIMIT) {
            Ok(None) => Load::None,
            Ok(Some(mut record)) => {
                if !record.cookies.valid() {
                    return Load::Invalid;
                }
                match Api::clean_account(record.account) {
                    Ok(account) => {
                        record.account = account;
                        Load::Found(record)
                    }
                    Err(_) => Load::Invalid,
                }
            }
            Err(sealed::Error::Io(_)) => Load::IoError,
            Err(sealed::Error::Limit | sealed::Error::Crypto | sealed::Error::Format) => {
                Load::Invalid
            }
        }
    }

    fn save(&self, record: &SavedSession) -> Result<(), &'static str> {
        let temp = sealed::seal(&self.path, SESSION_PURPOSE, SESSION_LIMIT, record)
            .map_err(|_| SAVE_SESSION_ERROR)?;
        temp.persist(&self.path).map_err(|_| SAVE_SESSION_ERROR)?;
        let marker = self.path.with_extension("revoked");
        if fs::remove_file(&marker).is_err_and(|error| error.kind() != ErrorKind::NotFound) {
            return Err(SAVE_SESSION_ERROR);
        }
        Ok(())
    }

    fn clear(&self) {
        let _ = sealed::remove_or_revoke(&self.path);
    }
}

pub enum Step {
    Device(Api, Device),
    TwoFactor(Api, Vec<TwoFactorMethod>),
    Connected(Api, Account),
    SignedOut,
}

pub struct Auth {
    agent: Option<String>,
    origin: String,
    store: SessionStore,
    saved: Option<SavedSession>,
    pub account: Option<(Api, Account)>,
    pub job: Job<LoginResult>,
    pub verify_job: Job<Result<Account, Failure>>,
    verify_pending: bool,
    pub verify_retry: Option<Instant>,
    verify_attempts: u8,
    pub approval: Option<Approval>,
    url: Option<Url>,
    pending_2fa: Option<(Api, Vec<TwoFactorMethod>)>,
    pub signing_out: bool,
    pub blocked_until: Option<Instant>,
    pub error: Option<String>,
}

pub fn allowed_main_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.host_str() == Some("tauri.localhost")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

pub fn allowed_device_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("vrchat.com")
        && url.path() == "/home/device"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

impl Auth {
    pub fn open(agent: Option<String>, dir: &Path) -> Self {
        Self::open_at(agent, dir, ORIGIN)
    }

    pub fn open_at(agent: Option<String>, dir: &Path, origin: &str) -> Self {
        let mut auth = Self {
            agent,
            origin: origin.to_owned(),
            store: SessionStore::new(dir),
            saved: None,
            account: None,
            job: Job::default(),
            verify_job: Job::default(),
            verify_pending: false,
            verify_retry: None,
            verify_attempts: 0,
            approval: None,
            url: None,
            pending_2fa: None,
            signing_out: false,
            blocked_until: None,
            error: None,
        };
        auth.restore_saved();
        auth
    }

    fn restore_saved(&mut self) {
        let Some(agent) = self.agent.as_deref() else {
            return;
        };
        match self.store.load() {
            Load::Found(record) => match Api::with_session(&self.origin, agent, &record.cookies) {
                Ok(api) => {
                    self.account = Some((api, record.account.clone()));
                    self.saved = Some(record);
                    self.verify_pending = true;
                }
                Err(_) => self.store.clear(),
            },
            Load::Invalid => self.store.clear(),
            Load::None | Load::IoError => {}
        }
    }

    fn reset_verify(&mut self) {
        self.verify_job.cancel();
        self.verify_pending = false;
        self.verify_retry = None;
        self.verify_attempts = 0;
    }

    fn schedule_verify(&mut self, delay: Duration) {
        self.verify_job.cancel();
        self.verify_pending = true;
        self.verify_retry = Some(Instant::now() + delay);
        self.verify_attempts = 0;
    }

    fn persist_session(&mut self) -> Option<&'static str> {
        let (api, account) = self.account.as_ref()?;
        let cookies = api.session_cookies()?;
        let record = SavedSession {
            account: account.clone(),
            cookies,
        };
        if self.saved.as_ref() == Some(&record) {
            return None;
        }
        match self.store.save(&record) {
            Ok(()) => {
                self.saved = Some(record);
                None
            }
            Err(message) => Some(message),
        }
    }

    fn clear_saved(&mut self) {
        self.saved = None;
        self.store.clear();
    }

    pub fn two_factor(&self) -> Option<Vec<TwoFactorMethod>> {
        self.pending_2fa
            .as_ref()
            .map(|(_, methods)| methods.clone())
    }

    pub fn ready(&self) -> Result<(), &'static str> {
        if self.blocked_until.is_some_and(|t| t > Instant::now()) {
            return Err("VRChat asked us to wait. Try again later.");
        }
        Ok(())
    }

    fn require_agent(&self) -> Result<String, &'static str> {
        self.agent
            .clone()
            .ok_or("Set VRC_TOGETHER_CONTACT to a public HTTPS URL and restart.")
    }

    pub fn start_password(
        &mut self,
        username: String,
        password: String,
    ) -> Result<(), &'static str> {
        self.ready()?;
        if self.job.busy() || self.account.is_some() {
            return Err("Sign-in is already in progress.");
        }
        if username.trim().is_empty() || password.is_empty() {
            return Err("Enter your VRChat username or email and password.");
        }
        let agent = self.require_agent()?;
        let origin = self.origin.clone();
        self.reset_verify();
        self.url = None;
        self.approval = None;
        self.pending_2fa = None;
        self.error = None;
        self.job.start(async move {
            let api = Api::new(&origin, &agent)?;
            match api.login(&username, &password).await? {
                LoginOutcome::Connected(user) => Ok(Step::Connected(api, user)),
                LoginOutcome::TwoFactor(methods) => Ok(Step::TwoFactor(api, methods)),
            }
        });
        Ok(())
    }

    pub fn verify_two_factor(
        &mut self,
        method: TwoFactorMethod,
        code: String,
    ) -> Result<(), &'static str> {
        self.ready()?;
        if self.job.busy() || self.account.is_some() {
            return Err("Sign-in is already in progress.");
        }
        let Some((api, methods)) = &self.pending_2fa else {
            return Err("Start sign-in again.");
        };
        if !methods.contains(&method) {
            return Err("Choose an available verification method.");
        }
        if code.trim().is_empty() {
            return Err("Enter the verification code.");
        }
        let api = api.clone();
        self.error = None;
        self.job.start(async move {
            let user = api.verify_two_factor(method, &code).await?;
            Ok(Step::Connected(api, user))
        });
        Ok(())
    }

    pub fn start_qr(&mut self) -> Result<(), &'static str> {
        self.ready()?;
        if self.job.busy() || self.account.is_some() {
            return Err("Sign-in is already in progress.");
        }
        let agent = self.require_agent()?;
        let origin = self.origin.clone();
        self.reset_verify();
        self.url = None;
        self.approval = None;
        self.pending_2fa = None;
        self.error = None;
        self.job.start(async move {
            let api = Api::new(&origin, &agent)?;
            let device = api.start().await?;
            Ok(Step::Device(api, device))
        });
        Ok(())
    }

    pub fn open_browser(&self) -> Result<(), &'static str> {
        let url = self.url.as_ref().ok_or("Start sign-in again.")?;
        if !allowed_device_url(url) {
            return Err(BROWSER_ERROR);
        }
        platform::open_external(url).map_err(|_| BROWSER_ERROR)
    }

    pub fn cancel(&mut self) {
        self.job.cancel();
        self.url = None;
        self.approval = None;
        self.pending_2fa = None;
        self.error = None;
    }

    pub fn shutdown(&mut self) -> Option<&'static str> {
        self.reset_verify();
        self.cancel();
        self.persist_session()
    }

    pub fn sign_out(&mut self) {
        if self.signing_out {
            return;
        }
        self.reset_verify();
        self.cancel();
        self.clear_saved();
        if let Some((api, _)) = self.account.take() {
            self.signing_out = true;
            self.job.start(async move {
                tokio::time::timeout(Duration::from_secs(3), api.logout())
                    .await
                    .map_err(|_| Failure::Timeout)??;
                Ok(Step::SignedOut)
            });
        }
    }

    pub fn failure(&mut self, error: Failure) {
        if let Failure::RateLimited(secs) = error {
            self.blocked_until = Some(Instant::now() + Duration::from_secs(secs));
        }
        if error == Failure::Expired {
            self.reset_verify();
            self.account = None;
            self.clear_saved();
        }
    }

    pub fn tick_verify(&mut self) {
        if !self.verify_pending
            || self.verify_job.busy()
            || self.job.busy()
            || self.signing_out
            || self.ready().is_err()
        {
            return;
        }
        if self.verify_retry.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let Some((api, _)) = &self.account else {
            self.verify_pending = false;
            return;
        };
        let api = api.clone();
        self.verify_attempts = self.verify_attempts.saturating_add(1);
        self.verify_retry = None;
        self.verify_job.start(async move { api.account().await });
    }

    pub fn complete_verify(
        &mut self,
        result: Result<Result<Account, Failure>, &'static str>,
    ) -> Option<&'static str> {
        if self.account.is_none() || self.signing_out {
            self.reset_verify();
            return None;
        }
        match result {
            Ok(Ok(fresh)) => {
                self.schedule_verify(VERIFY_REFRESH_INTERVAL);
                if let Some((_, account)) = &mut self.account {
                    *account = fresh;
                }
                self.persist_session()
            }
            Ok(Err(Failure::Expired)) => {
                self.failure(Failure::Expired);
                self.error = Some(Failure::Expired.message());
                None
            }
            Ok(Err(Failure::RateLimited(secs))) => {
                self.failure(Failure::RateLimited(secs));
                self.verify_retry =
                    Some(Instant::now() + Duration::from_secs(secs).max(VERIFY_REFRESH_INTERVAL));
                None
            }
            Ok(Err(Failure::Network | Failure::Timeout | Failure::Http(_))) | Err(_) => {
                let delay = match self.verify_attempts {
                    1 => Duration::from_secs(30),
                    2 => Duration::from_secs(120),
                    _ => VERIFY_REFRESH_INTERVAL,
                };
                self.verify_retry = Some(Instant::now() + delay);
                None
            }
            Ok(Err(
                Failure::Credentials
                | Failure::VerifyEmail
                | Failure::InvalidCode
                | Failure::Declined
                | Failure::Forbidden
                | Failure::Invalid,
            )) => {
                self.verify_retry = Some(Instant::now() + VERIFY_REFRESH_INTERVAL);
                None
            }
        }
    }

    pub fn complete(&mut self, result: Result<LoginResult, &'static str>) -> Option<&'static str> {
        if let Ok(Ok(Step::Device(api, device))) = result {
            match (device.url(), device.approval()) {
                (Ok(url), Ok(approval)) if allowed_device_url(&url) => {
                    self.url = Some(url);
                    self.approval = Some(approval);
                    self.job.start(async move {
                        let user = api.wait(device).await?;
                        Ok(Step::Connected(api, user))
                    });
                }
                _ => self.error = Some(Failure::Invalid.message()),
            }
            return None;
        }
        if let Ok(Ok(Step::TwoFactor(api, methods))) = result {
            self.pending_2fa = Some((api, methods));
            self.error = None;
            return None;
        }
        if matches!(result, Ok(Err(Failure::InvalidCode))) && self.pending_2fa.is_some() {
            self.error = Some(Failure::InvalidCode.message());
            return None;
        }
        self.cancel();
        if self.signing_out {
            self.signing_out = false;
            if !matches!(result, Ok(Ok(Step::SignedOut))) {
                self.error = Some("Signed out here. Couldn’t confirm sign-out with VRChat.".into());
            }
            return None;
        }
        match result {
            Ok(Ok(Step::Connected(api, user))) => {
                self.schedule_verify(VERIFY_REFRESH_INTERVAL);
                self.account = Some((api, user));
                self.persist_session()
            }
            Ok(Err(err)) => {
                self.error = Some(err.message());
                self.failure(err);
                None
            }
            Err(msg) => {
                self.error = Some(msg.into());
                None
            }
            Ok(Ok(Step::Device(..) | Step::TwoFactor(..) | Step::SignedOut)) => None,
        }
    }
}
