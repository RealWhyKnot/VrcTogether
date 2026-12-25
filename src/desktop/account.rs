use super::{job::Job, platform};
use std::time::Duration;
use tokio::time::Instant;
use url::Url;
use vrctogether::api::{
    Account, Api, Approval, Device, Failure, LoginOutcome, ORIGIN, TwoFactorMethod,
};

const BROWSER_ERROR: &str = "Can’t open your browser. Scan the QR code with your phone.";
type LoginResult = Result<Step, Failure>;

pub enum Step {
    Device(Api, Device),
    TwoFactor(Api, Vec<TwoFactorMethod>),
    Connected(Api, Account),
    SignedOut,
}

pub struct Auth {
    agent: Option<String>,
    pub account: Option<(Api, Account)>,
    pub job: Job<LoginResult>,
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
    pub fn new(agent: Option<String>) -> Self {
        Self {
            agent,
            account: None,
            job: Job::default(),
            approval: None,
            url: None,
            pending_2fa: None,
            signing_out: false,
            blocked_until: None,
            error: None,
        }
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
            .ok_or("Set VRC_TOGETHER_CONTACT to a project URL before starting this local build.")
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
        self.url = None;
        self.approval = None;
        self.pending_2fa = None;
        self.error = None;
        self.job.start(async move {
            let api = Api::new(ORIGIN, &agent)?;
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
        self.url = None;
        self.approval = None;
        self.pending_2fa = None;
        self.error = None;
        self.job.start(async move {
            let api = Api::new(ORIGIN, &agent)?;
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

    pub fn sign_out(&mut self) {
        if self.signing_out {
            return;
        }
        self.cancel();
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
            self.account = None;
        }
    }

    pub fn complete(&mut self, result: Result<LoginResult, &'static str>) {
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
            return;
        }
        if let Ok(Ok(Step::TwoFactor(api, methods))) = result {
            self.pending_2fa = Some((api, methods));
            self.error = None;
            return;
        }
        if matches!(result, Ok(Err(Failure::InvalidCode))) && self.pending_2fa.is_some() {
            self.error = Some(Failure::InvalidCode.message());
            return;
        }
        self.cancel();
        if self.signing_out {
            self.signing_out = false;
            if !matches!(result, Ok(Ok(Step::SignedOut))) {
                self.error = Some("Signed out here. Couldn’t confirm sign-out with VRChat.".into());
            }
            return;
        }
        match result {
            Ok(Ok(Step::Connected(api, user))) => {
                self.account = Some((api, user));
            }
            Ok(Err(err)) => {
                self.error = Some(err.message());
                self.failure(err);
            }
            Err(msg) => self.error = Some(msg.into()),
            Ok(Ok(Step::Device(..) | Step::TwoFactor(..) | Step::SignedOut)) => {}
        }
    }
}
