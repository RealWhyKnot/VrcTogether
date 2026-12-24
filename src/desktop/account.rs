use super::job::Job;
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, webview::NewWindowResponse};
use tokio::time::Instant;
use url::Url;
use vrctogether::api::{Account, Api, Approval, Device, Failure, ORIGIN};

const WINDOW_ERROR: &str = "Can’t open VRChat here. Scan the code with your phone.";
type LoginResult = Result<Step, Failure>;

pub enum Step {
    Device(Api, Device),
    Connected(Api, Account),
    SignedOut,
}

pub struct Auth {
    agent: Option<String>,
    pub account: Option<(Api, Account)>,
    pub job: Job<LoginResult>,
    pub approval: Option<Approval>,
    url: Option<Url>,
    pub signing_out: bool,
    pub blocked_until: Option<Instant>,
    pub error: Option<String>,
}

pub fn allowed_signin_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some(
                "vrchat.com"
                    | "www.vrchat.com"
                    | "accounts.google.com"
                    | "discord.com"
                    | "appleid.apple.com"
            )
        )
}

pub fn allowed_main_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.host_str() == Some("tauri.localhost")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

fn close_page(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("signin") {
        let _ = window.destroy();
    }
}

impl Auth {
    pub fn new(agent: Option<String>) -> Self {
        Self {
            agent,
            account: None,
            job: Job::default(),
            approval: None,
            url: None,
            signing_out: false,
            blocked_until: None,
            error: None,
        }
    }

    pub fn ready(&self) -> Result<(), &'static str> {
        if self.blocked_until.is_some_and(|t| t > Instant::now()) {
            return Err("VRChat asked us to wait. Try again later.");
        }
        Ok(())
    }

    pub fn start(&mut self) -> Result<(), &'static str> {
        self.ready()?;
        if self.job.busy() || self.account.is_some() {
            return Err("Sign-in is already in progress.");
        }
        self.error = None;
        let agent = self
            .agent
            .clone()
            .ok_or("Set VRC_TOGETHER_CONTACT to a project URL before starting this local build.")?;
        self.job.start(async move {
            let api = Api::new(ORIGIN, &agent)?;
            let device = api.start().await?;
            Ok(Step::Device(api, device))
        });
        Ok(())
    }

    pub fn page(&self, app: &AppHandle) -> Result<(), &'static str> {
        let url = self.url.clone().ok_or("Start sign-in again.")?;
        if let Some(w) = app.get_webview_window("signin") {
            let _ = w.unminimize();
            let _ = w.show();
            return w.set_focus().map_err(|_| WINDOW_ERROR);
        }
        WebviewWindowBuilder::new(app, "signin", WebviewUrl::External(url))
            .title("Sign in on vrchat.com")
            .inner_size(960., 740.)
            .incognito(true)
            .disable_drag_drop_handler()
            .on_navigation(allowed_signin_url)
            .on_new_window(|_, _| NewWindowResponse::Deny)
            .on_download(|_, _| false)
            .build()
            .map_err(|_| WINDOW_ERROR)?;
        Ok(())
    }

    pub fn cancel(&mut self, app: &AppHandle) {
        self.job.cancel();
        self.url = None;
        self.approval = None;
        self.error = None;
        close_page(app);
    }

    pub fn sign_out(&mut self, app: &AppHandle) {
        if self.signing_out {
            return;
        }
        self.cancel(app);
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

    pub fn complete(&mut self, app: &AppHandle, result: Result<LoginResult, &'static str>) {
        if let Ok(Ok(Step::Device(api, device))) = result {
            match (device.url(), device.approval()) {
                (Ok(url), Ok(approval)) => {
                    self.url = Some(url);
                    self.approval = Some(approval);
                    self.job.start(async move {
                        let user = api.wait(device).await?;
                        Ok(Step::Connected(api, user))
                    });
                    if let Err(e) = self.page(app) {
                        self.error = Some(e.into());
                    }
                }
                _ => self.error = Some(Failure::Invalid.message()),
            }
            return;
        }
        self.cancel(app);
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
            _ => {}
        }
    }
}
