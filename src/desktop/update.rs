use super::job::Job;
use reqwest::{Client, redirect::Policy};
use serde::Serialize;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::time::Instant;
use vrctogether::{
    feed::{Feed, INVALID, display_version},
    net::bounded,
};

const OFFLINE: &str = "Couldn’t check GitHub. Try again later.";
const BAD_SIGNATURE: &str = "The update signature is invalid. Keep your current version.";
const UNAVAILABLE: &str = "Updates are available in signed builds.";
const PERIOD: Duration = Duration::from_secs(6 * 3600);

pub struct Package {
    release: Update,
    data: Vec<u8>,
}

type Download = Result<Option<Package>, &'static str>;

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    version: String,
    available: bool,
    busy: bool,
    ready: Option<String>,
    message: Option<String>,
}

pub struct Updates {
    feed: Option<Feed>,
    package: Option<Package>,
    next: Instant,
    message: Option<String>,
    pub job: Job<Download>,
}

impl Updates {
    pub fn new(app: &AppHandle) -> Self {
        let feed = app.config().plugins.0.get("updater").and_then(|cfg| {
            if cfg.get("pubkey")?.as_str()?.trim().is_empty()
                || cfg.get("requireSignedVersion")?.as_bool() != Some(true)
            {
                return None;
            }
            let endpoints = cfg.get("endpoints")?.as_array()?;
            if endpoints.len() != 1 {
                return None;
            }
            Feed::parse(endpoints[0].as_str()?).ok()
        });
        Self {
            feed,
            package: None,
            next: Instant::now(),
            message: None,
            job: Job::default(),
        }
    }

    pub fn agent(&self) -> Option<String> {
        let contact = self
            .feed
            .as_ref()
            .map(|f| f.repo.clone())
            .or_else(|| option_env!("VRC_TOGETHER_CONTACT").map(str::to_owned))
            .or_else(|| std::env::var("VRC_TOGETHER_CONTACT").ok())?;
        let contact = contact.trim();
        let url = url::Url::parse(contact).ok()?;
        let has_public_domain = matches!(
            url.host(),
            Some(url::Host::Domain(domain))
                if domain.contains('.') && !domain.eq_ignore_ascii_case("localhost")
        );
        (url.scheme() == "https"
            && has_public_domain
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && contact.len() <= 256
            && contact.bytes().all(|b| b.is_ascii_graphic()))
        .then(|| {
            format!(
                "VrcTogether/{} {contact}",
                option_env!("VRC_TOGETHER_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
            )
        })
    }

    pub fn view(&self) -> UpdateView {
        let raw_version = option_env!("VRC_TOGETHER_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
        UpdateView {
            version: display_version(raw_version),
            available: self.feed.is_some(),
            busy: self.job.busy(),
            ready: self
                .package
                .as_ref()
                .map(|p| display_version(&p.release.version)),
            message: self.message.clone(),
        }
    }

    pub fn cancel(&mut self) {
        self.job.cancel();
        self.package = None;
        self.message = None;
        self.next = Instant::now();
    }

    pub fn tick(&mut self, app: &AppHandle) {
        if self.feed.is_some()
            && self.next <= Instant::now()
            && self.package.is_none()
            && !self.job.busy()
        {
            let _ = self.check(app);
        }
    }

    pub fn check(&mut self, app: &AppHandle) -> Result<(), &'static str> {
        let feed = self.feed.clone().ok_or(UNAVAILABLE)?;
        if !self.job.busy() && self.package.is_none() {
            let app = app.clone();
            self.message = None;
            self.next = Instant::now() + PERIOD;
            self.job.start(async move { download(&app, feed).await });
        }
        Ok(())
    }

    pub fn complete(&mut self, outcome: Result<Download, &'static str>) {
        self.message = match outcome.and_then(|r| r) {
            Ok(Some(package)) => {
                self.package = Some(package);
                None
            }
            Ok(None) => Some("You’re up to date.".into()),
            Err(e) => {
                self.next = Instant::now() + Duration::from_secs(30 * 60);
                Some(e.into())
            }
        };
    }

    pub fn install(&mut self, restart: bool) -> Result<(), &'static str> {
        let package = self.package.take().ok_or("Check for updates first.")?;
        package
            .release
            .restart_after_install(restart)
            .install(package.data)
            .map_err(|_| {
                let msg = "Couldn’t start the installer. Check for updates again.";
                self.message = Some(msg.into());
                msg
            })
    }

    pub fn staged(&self) -> bool {
        self.package.is_some()
    }
}

async fn download(app: &AppHandle, feed: Feed) -> Download {
    let allowed = feed.clone();
    let client = Client::builder()
        .https_only(true)
        .min_tls_version(reqwest::tls::Version::TLS_1_2)
        .connect_timeout(Duration::from_secs(8))
        .redirect(Policy::custom(move |attempt| {
            if attempt.previous().len() <= 4 && allowed.allows_redirect(attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .user_agent(concat!("VrcTogether/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| OFFLINE)?;
    let response = client
        .get(feed.endpoint())
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|_| OFFLINE)?;
    if !response.status().is_success() {
        return Err(OFFLINE);
    }
    let data = bounded(response, 64 * 1024).await?;
    let manifest = serde_json::from_slice(&data).map_err(|_| INVALID)?;
    let updater = app.updater().map_err(|_| UNAVAILABLE)?;
    let Some(release) = updater.restore_update(manifest).map_err(|_| INVALID)? else {
        return Ok(None);
    };
    if !feed.accepts(&release.download_url, &release.version) {
        return Err(INVALID);
    }
    let response = client
        .get(release.download_url.clone())
        .timeout(Duration::from_secs(180))
        .send()
        .await
        .map_err(|_| OFFLINE)?
        .error_for_status()
        .map_err(|_| OFFLINE)?;
    if !response.status().is_success() {
        return Err(INVALID);
    }
    let data = bounded(response, 128 * 1024 * 1024).await?;
    if !data.starts_with(b"MZ") {
        return Err(INVALID);
    }
    release.verify(&data).map_err(|_| BAD_SIGNATURE)?;
    Ok(Some(Package { release, data }))
}
