use semver::Version;
use url::Url;

pub const INVALID: &str = "The update source doesn’t match this build.";

#[derive(Clone)]
pub struct Feed {
    pub repo: String,
    owner: String,
    name: String,
}

pub fn calver_tag(version: &Version) -> Option<String> {
    if version.major < 2020 || !version.pre.is_empty() || !version.build.is_empty() {
        return None;
    }
    let month = version.minor / 100;
    let day = version.minor % 100;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(format!(
        "v{}.{}.{}.{}",
        version.major, month, day, version.patch
    ))
}

pub fn display_version(raw: &str) -> String {
    let Ok(version) = Version::parse(raw) else {
        return raw.to_owned();
    };
    if let Some(tag) = calver_tag(&version) {
        return tag.trim_start_matches('v').to_owned();
    }
    raw.to_owned()
}

impl Feed {
    pub fn parse(url: &str) -> Result<Self, &'static str> {
        let repo = url
            .strip_suffix("/releases/latest/download/latest.json")
            .ok_or(INVALID)?;
        let mut segments = repo
            .strip_prefix("https://github.com/")
            .ok_or(INVALID)?
            .split('/');
        let owner = segments.next().ok_or(INVALID)?;
        let name = segments.next().ok_or(INVALID)?;
        for part in [owner, name] {
            if matches!(part, "" | "." | "..")
                || !part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
            {
                return Err(INVALID);
            }
        }
        if segments.next().is_some() {
            return Err(INVALID);
        }
        Ok(Self {
            repo: repo.into(),
            owner: owner.into(),
            name: name.into(),
        })
    }

    pub fn endpoint(&self) -> String {
        format!("{}/releases/latest/download/latest.json", self.repo)
    }

    pub fn accepts(&self, url: &Url, announced: &str) -> bool {
        let Ok(version) = Version::parse(announced) else {
            return false;
        };
        if !version.pre.is_empty() || !version.build.is_empty() {
            return false;
        }
        let semver_url = format!(
            "{}/releases/download/v{version}/VrcTogether-{version}-x64-setup.exe",
            self.repo
        );
        if url.as_str() == semver_url {
            return true;
        }
        if let Some(tag) = calver_tag(&version) {
            let label = tag.trim_start_matches('v');
            let calver_url = format!(
                "{}/releases/download/{tag}/VrcTogether-{label}-x64-setup.exe",
                self.repo
            );
            return url.as_str() == calver_url;
        }
        false
    }

    pub fn allows_redirect(&self, url: &Url) -> bool {
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
        {
            return false;
        }
        if matches!(
            url.host_str(),
            Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
        ) {
            return true;
        }
        if url.host_str() != Some("github.com") {
            return false;
        }
        let Some(mut segments) = url.path_segments() else {
            return false;
        };
        segments
            .next()
            .is_some_and(|owner| owner.eq_ignore_ascii_case(&self.owner))
            && segments
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case(&self.name))
            && segments.next() == Some("releases")
            && segments.next() == Some("download")
            && segments.next().is_some_and(|tag| !tag.is_empty())
    }
}
