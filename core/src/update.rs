//! Newer versions from the releases on GitHub. On a thread of its own, as everything here blocks.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use semver::Version;
use serde::Deserialize;

use crate::format::now;

#[cfg(target_os = "macos")]
mod macos;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Also for a download by hand.
pub const RELEASES: &str = "https://github.com/ohrstrom/edinburgh-app/releases";
const API: &str = "https://api.github.com/repos/ohrstrom/edinburgh-app/releases?per_page=30";
const INTERVAL: Duration = Duration::from_secs(24 * 3600);
/// After a check that failed, e.g. because the computer was offline.
const RETRY: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Check,
    Install,
    /// Check at start and once a day.
    Automatic(bool),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Activity {
    #[default]
    Idle,
    Checking,
    /// 0 to 1
    Downloading(f32),
    Installing,
    /// The new version starts as soon as this one is closed.
    Installed,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub activity: Activity,
    /// Newer than the running version.
    pub available: Option<Release>,
    /// This copy can be replaced. Otherwise the release has to be downloaded by hand.
    pub installable: bool,
    /// Unix time of the last successful check.
    pub checked: Option<i64>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// Page with the notes and the packages.
    pub page: String,
    pub packages: Vec<Package>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
    pub size: u64,
    /// sha256:…
    pub digest: Option<String>,
}

pub struct Updater {
    requests: Sender<Request>,
    shared: Shared,
}

impl Updater {
    /// `notify` is called after each change of the status.
    pub fn spawn(notify: impl Fn() + Send + Sync + 'static) -> std::io::Result<Self> {
        let (requests, receiver) = channel();
        let shared = Shared {
            status: Default::default(),
            notify: Arc::new(notify),
        };
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("update".into())
            .spawn(move || run(&receiver, &worker))?;
        Ok(Self { requests, shared })
    }

    pub fn send(&self, request: Request) {
        let _ = self.requests.send(request);
    }

    pub fn status(&self) -> Status {
        self.shared.lock().clone()
    }
}

#[derive(Clone)]
struct Shared {
    status: Arc<Mutex<Status>>,
    notify: Arc<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Status)) {
        change(&mut self.lock());
        (self.notify)();
    }
}

fn run(requests: &Receiver<Request>, shared: &Shared) {
    let mut automatic = false;
    let mut due = Instant::now();
    loop {
        let request = if automatic {
            match requests.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Err(RecvTimeoutError::Timeout) => Request::Check,
                Err(RecvTimeoutError::Disconnected) => return,
                Ok(request) => request,
            }
        } else {
            let Ok(request) = requests.recv() else { return };
            request
        };
        match request {
            Request::Automatic(value) => automatic = value,
            Request::Check => {
                let checked = check(shared);
                due = Instant::now() + if checked { INTERVAL } else { RETRY };
            }
            Request::Install => install(shared),
        }
    }
}

fn check(shared: &Shared) -> bool {
    shared.change(|s| s.activity = Activity::Checking);
    let result = latest();
    if let Err(error) = &result {
        tracing::warn!("Check for updates failed: {error:#}");
    }
    let succeeded = result.is_ok();
    shared.change(|s| {
        s.activity = Activity::Idle;
        s.error = None;
        match result {
            Ok(release) => {
                s.installable = release.as_ref().is_some_and(installable);
                s.available = release;
                s.checked = Some(now());
            }
            Err(_) => s.error = Some("The check for updates failed".into()),
        }
    });
    succeeded
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .user_agent("edinburgh-app")
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(1800)))
        .build()
        .into()
}

fn latest() -> Result<Option<Release>> {
    let mut response = agent()
        .get(API)
        .header("Accept", "application/vnd.github+json")
        .call()?;
    newest(&response.body_mut().read_to_string()?, VERSION)
}

/// The newest release after `running`. Release candidates are only for those who have one.
fn newest(releases: &str, running: &str) -> Result<Option<Release>> {
    #[derive(Deserialize)]
    struct Entry {
        tag_name: String,
        html_url: String,
        draft: bool,
        prerelease: bool,
        assets: Vec<Package>,
    }
    let running = Version::parse(running)?;
    let entries: Vec<Entry> = serde_json::from_str(releases).context("unexpected answer")?;
    let releases = entries.into_iter().filter_map(|entry| {
        let version = Version::parse(entry.tag_name.strip_prefix('v')?).ok()?;
        let candidate = entry.prerelease || !version.pre.is_empty();
        let wanted = !entry.draft && version > running && (!candidate || !running.pre.is_empty());
        wanted.then_some(Release {
            version,
            page: entry.html_url,
            packages: entry.assets,
        })
    });
    Ok(releases.max_by(|a, b| a.version.cmp(&b.version)))
}

#[cfg(target_os = "macos")]
fn installable(release: &Release) -> bool {
    macos::package(release).is_some() && macos::replaceable().is_some()
}

#[cfg(not(target_os = "macos"))]
fn installable(_: &Release) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn install(shared: &Shared) {
    let Some(release) = shared.lock().available.clone() else {
        return;
    };
    shared.change(|s| {
        s.activity = Activity::Downloading(0.0);
        s.error = None;
    });
    let result = macos::install(&release, |activity| {
        shared.change(|s| s.activity = activity);
    });
    if let Err(error) = &result {
        tracing::error!("Update to {} failed: {error:#}", release.version);
    }
    shared.change(|s| match result {
        Ok(()) => s.activity = Activity::Installed,
        Err(error) => {
            s.activity = Activity::Idle;
            s.error = Some(format!("The update failed: {error}"));
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn install(_: &Shared) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(running: &str, tags: &[(&str, bool, bool)]) -> Option<String> {
        let entries = tags.iter().map(|(tag, draft, prerelease)| {
            serde_json::json!({
                "tag_name": tag,
                "html_url": format!("{RELEASES}/tag/{tag}"),
                "draft": draft,
                "prerelease": prerelease,
                "assets": [{
                    "name": "a.dmg", "browser_download_url": "https://a", "size": 1, "digest": null
                }],
            })
        });
        let releases = serde_json::Value::from_iter(entries).to_string();
        let newest = newest(&releases, running).unwrap();
        newest.map(|r| r.version.to_string())
    }

    #[test]
    fn finds_the_newest_release() {
        let tags = [
            ("v2027.1.5", false, false),
            ("v2027.1.12", false, false),
            ("v2026.12.17", false, false),
            ("nightly", false, false),
            ("v2028.1.1", true, false),
        ];
        assert_eq!(found("2026.12.17", &tags).unwrap(), "2027.1.12");
        assert_eq!(found("2027.1.12", &tags), None);
        assert_eq!(found("2027.1.12", &[]), None);
    }

    #[test]
    fn offers_release_candidates_only_to_those_who_have_one() {
        let tags = [
            ("v2027.1.5-rc.10", false, true),
            ("v2027.1.5-rc.9", false, true),
        ];
        assert_eq!(found("2027.1.5-rc.2", &tags).unwrap(), "2027.1.5-rc.10");
        assert_eq!(found("2026.12.17", &tags), None);
        let tags = [tags[0], ("v2027.1.5", false, false)];
        assert_eq!(found("2027.1.5-rc.2", &tags).unwrap(), "2027.1.5");
    }

    #[test]
    fn reports_an_unexpected_answer() {
        assert!(newest(r#"{"message": "Not Found"}"#, VERSION).is_err());
    }
}
