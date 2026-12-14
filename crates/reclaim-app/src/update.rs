//! Update channels (platform independent): versions, GitHub releases, the choice of the
//! release to offer, and the local `update.toml` (ADR-0005).
//!
//! - **Stable** offers the newest published release that is not a pre-release.
//! - **Preview** offers the newest published release of either kind, so a Stable that has
//!   overtaken the last preview is offered too.
//! - On Stable, a preview build that is newer than the newest Stable is offered a
//!   **rollback** to that Stable, which the user has to confirm. This is the only case in
//!   which an older version is offered.
//!
//! Nothing here touches the network; the Windows adapter fetches the release list and
//! hands the JSON to [`parse_releases`].

use std::cmp::Ordering;
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// GitHub repository that publishes the releases.
pub const REPO: &str = "messire/reclaim";
/// Release list, newest first (one page of 100). Unauthenticated: 60 requests per hour per
/// address.
pub const RELEASES_URL: &str = "https://api.github.com/repos/messire/reclaim/releases?per_page=100";
/// The newest Stable (GitHub's "latest": published, not a pre-release), fetched as well so
/// a long run of previews cannot push the last Stable off the list page.
pub const LATEST_URL: &str = "https://api.github.com/repos/messire/reclaim/releases/latest";
/// Settings file next to `settings.toml`. A separate file, so versions without update
/// channels neither read nor rewrite it.
pub const FILE: &str = "update.toml";
/// Name suffix of the installer asset.
pub const SETUP_SUFFIX: &str = "-windows-x64-setup.exe";
/// Checksum asset written by the release workflow.
pub const SUMS: &str = "SHA256SUMS";

/// Release channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    /// Releases that are not marked as pre-release.
    #[default]
    Stable,
    /// Pre-releases (`vX.Y.Z-preview.N`) and Stable, whichever is newer.
    Preview,
}

impl Channel {
    /// Display name.
    pub fn name(self) -> &'static str {
        match self {
            Channel::Stable => "Stable",
            Channel::Preview => "Preview",
        }
    }
}

/// Contents of `update.toml`. Unknown keys are ignored and missing ones take defaults, so
/// the file stays readable in both directions between versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// Channel to follow.
    pub channel: Channel,
    /// Check once shortly after start and then every hour while running.
    pub check_automatically: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            channel: Channel::Stable,
            check_automatically: true,
        }
    }
}

impl UpdateSettings {
    /// Reads `dir/update.toml`; a missing or unreadable file gives the defaults.
    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Writes `dir/update.toml`.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        let tmp = dir.join("update.toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, dir.join(FILE))
    }
}

/// One pre-release identifier (SemVer §9).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Ident {
    Num(u64),
    Text(String),
}

impl Ord for Ident {
    // SemVer §11.4: numeric identifiers compare numerically and sort before text ones.
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Ident::Num(a), Ident::Num(b)) => a.cmp(b),
            (Ident::Num(_), Ident::Text(_)) => Ordering::Less,
            (Ident::Text(_), Ident::Num(_)) => Ordering::Greater,
            (Ident::Text(a), Ident::Text(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for Ident {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A SemVer version such as `0.4.0` or `0.4.0-preview.2`. Build metadata (`+...`) is
/// dropped, as SemVer ignores it for precedence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<Ident>,
}

impl Version {
    /// Parses `X.Y.Z[-pre][+build]`, with or without a leading `v`.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let s = s.strip_prefix('v').unwrap_or(s);
        let s = s.split_once('+').map_or(s, |(v, _)| v);
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let num = |p: &str| -> Option<u64> {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            if p.len() > 1 && p.starts_with('0') {
                return None;
            }
            p.parse().ok()
        };
        let mut parts = core.split('.');
        let major = num(parts.next()?)?;
        let minor = num(parts.next()?)?;
        let patch = num(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        let mut idents = Vec::new();
        if let Some(pre) = pre {
            for p in pre.split('.') {
                if p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                    return None;
                }
                idents.push(match num(p) {
                    Some(n) => Ident::Num(n),
                    None if p.bytes().all(|b| b.is_ascii_digit()) => return None,
                    None => Ident::Text(p.to_owned()),
                });
            }
        }
        Some(Self {
            major,
            minor,
            patch,
            pre: idents,
        })
    }

    /// Whether this is a pre-release (`-preview.N` and the like).
    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                // SemVer §11.3: a pre-release is lower than the release itself.
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        for (i, p) in self.pre.iter().enumerate() {
            f.write_str(if i == 0 { "-" } else { "." })?;
            match p {
                Ident::Num(n) => write!(f, "{n}")?,
                Ident::Text(t) => f.write_str(t)?,
            }
        }
        Ok(())
    }
}

/// A published release that can be installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Version from the tag.
    pub version: Version,
    /// Tag, such as `v0.4.0-preview.1`.
    pub tag: String,
    /// Marked as pre-release on GitHub.
    pub prerelease: bool,
    /// Release page.
    pub page: String,
    /// Installer file name.
    pub setup_name: String,
    /// Installer download address.
    pub setup_url: String,
    /// Installer size in bytes.
    pub setup_size: u64,
    /// `SHA256SUMS` download address, if the release has one.
    pub sums_url: Option<String>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

/// Installable releases from the GitHub `releases` JSON: published (not draft), with a
/// SemVer tag and an installer asset. Anything else is skipped.
pub fn parse_releases(json: &str) -> Result<Vec<Release>, String> {
    let list: Vec<ApiRelease> =
        serde_json::from_str(json).map_err(|e| format!("unexpected answer from GitHub: {e}"))?;
    Ok(list
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let version = Version::parse(&r.tag_name)?;
            let setup = r.assets.iter().find(|a| {
                a.name.starts_with("reclaim-")
                    && a.name.ends_with(SETUP_SUFFIX)
                    && a.browser_download_url.starts_with("https://")
            })?;
            let sums_url = r
                .assets
                .iter()
                .find(|a| a.name == SUMS && a.browser_download_url.starts_with("https://"))
                .map(|a| a.browser_download_url.clone());
            Some(Release {
                version,
                tag: r.tag_name,
                prerelease: r.prerelease,
                page: r.html_url,
                setup_name: setup.name.clone(),
                setup_url: setup.browser_download_url.clone(),
                setup_size: setup.size,
                sums_url,
            })
        })
        .collect())
}

/// [`parse_releases`] for the single release object of `releases/latest`.
pub fn parse_release(json: &str) -> Result<Vec<Release>, String> {
    let one: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("unexpected answer from GitHub: {e}"))?;
    parse_releases(&serde_json::Value::Array(vec![one]).to_string())
}

/// Both answers together, each release once.
pub fn merge(mut list: Vec<Release>, latest: Vec<Release>) -> Vec<Release> {
    for r in latest {
        if !list.iter().any(|l| l.tag == r.tag) {
            list.push(r);
        }
    }
    list
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    /// Nothing newer on the channel.
    UpToDate,
    /// A newer release on the channel.
    Update(Release),
    /// The running preview is newer than the newest Stable; installing that Stable needs
    /// the user's confirmation.
    Rollback(Release),
}

/// The release to offer to `current` on `channel`.
pub fn choose(releases: &[Release], current: &Version, channel: Channel) -> Offer {
    let best = releases
        .iter()
        .filter(|r| match channel {
            // A Stable is a full release on GitHub and a plain X.Y.Z tag.
            Channel::Stable => !r.prerelease && !r.version.is_prerelease(),
            Channel::Preview => true,
        })
        .max_by(|a, b| a.version.cmp(&b.version));
    match best {
        Some(r) if r.version > *current => Offer::Update(r.clone()),
        Some(r) if channel == Channel::Stable && current.is_prerelease() => {
            Offer::Rollback(r.clone())
        }
        _ => Offer::UpToDate,
    }
}

/// The hash `SHA256SUMS` lists for `file` (lower-case hex), if any.
pub fn expected_sha256(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let hash = it.next()?;
        let name = it.next()?.trim_start_matches('*');
        (name.eq_ignore_ascii_case(file)
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| hash.to_ascii_lowercase())
    })
}

/// Lower-case hex of `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Where an update stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// No check yet.
    Idle,
    /// The release list is being fetched.
    Checking,
    /// The last check's answer.
    Found(Offer),
    /// The installer is being downloaded and verified.
    Downloading(Release),
    /// The installer was started; Reclaim is about to exit.
    Installing(Release),
    /// A check or a download failed.
    Failed(String),
}

/// What the adapter has to do after an intent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Nothing.
    None,
    /// Fetch the release list; pass the serial back to [`UpdateState::checked`].
    Check(u64),
    /// Download, verify and run the installer of this release.
    Install(Release),
    /// Open this release page in the browser (a copy not installed by the installer).
    OpenPage(String),
}

/// The update section of Settings, as text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateView {
    /// Preview channel selected.
    pub preview: bool,
    /// Automatic checks on.
    pub automatic: bool,
    /// Status line.
    pub status: String,
    /// Label of the action button; empty hides it.
    pub action: String,
    /// "Check now" is available.
    pub can_check: bool,
    /// Short note for the status bar when an update is waiting; empty otherwise.
    pub badge: String,
    /// The rollback confirmation is open.
    pub confirm_open: bool,
    /// Confirmation title.
    pub confirm_title: String,
    /// Confirmation text.
    pub confirm_body: String,
    /// Confirmation button.
    pub confirm_ok: String,
}

/// Update channel state behind the Settings section.
#[derive(Debug, Clone)]
pub struct UpdateState {
    settings: UpdateSettings,
    current: Version,
    /// Installed by the installer (so its installer can replace it).
    installed: bool,
    phase: Phase,
    confirm_open: bool,
    serial: u64,
}

impl UpdateState {
    /// State for the running `current` version.
    pub fn new(settings: UpdateSettings, current: &str, installed: bool) -> Self {
        Self {
            settings,
            current: Version::parse(current).unwrap_or(Version {
                major: 0,
                minor: 0,
                patch: 0,
                pre: Vec::new(),
            }),
            installed,
            phase: Phase::Idle,
            confirm_open: false,
            serial: 0,
        }
    }

    /// Settings in effect.
    pub fn settings(&self) -> &UpdateSettings {
        &self.settings
    }

    /// Current phase.
    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    fn busy(&self) -> bool {
        matches!(self.phase, Phase::Downloading(_) | Phase::Installing(_))
    }

    /// A timed check: like [`Self::check`], but it never closes the rollback confirmation
    /// the user is looking at.
    pub fn auto_check(&mut self) -> Action {
        if self.confirm_open {
            return Action::None;
        }
        self.check()
    }

    /// Starts a check unless a download or install is under way.
    pub fn check(&mut self) -> Action {
        if self.busy() {
            return Action::None;
        }
        self.serial += 1;
        self.phase = Phase::Checking;
        self.confirm_open = false;
        Action::Check(self.serial)
    }

    /// The answer of check `serial`; answers of superseded checks are dropped.
    pub fn checked(&mut self, serial: u64, releases: Result<Vec<Release>, String>) {
        if serial != self.serial || self.phase != Phase::Checking {
            return;
        }
        self.phase = match releases {
            Ok(rs) => Phase::Found(choose(&rs, &self.current, self.settings.channel)),
            Err(e) => Phase::Failed(crate::strings::trf("update.check_failed", &[("error", &e)])),
        };
    }

    /// Switches the channel; a change starts a check right away. The caller saves
    /// [`Self::settings`] when the returned flag is set.
    pub fn set_channel(&mut self, channel: Channel) -> (bool, Action) {
        if self.settings.channel == channel {
            return (false, Action::None);
        }
        self.settings.channel = channel;
        (true, self.check())
    }

    /// Turns automatic checks on or off; returns whether it changed.
    pub fn set_automatic(&mut self, on: bool) -> bool {
        let changed = self.settings.check_automatically != on;
        self.settings.check_automatically = on;
        changed
    }

    /// The action button: install an update, or ask before a rollback.
    pub fn act(&mut self) -> Action {
        let Phase::Found(offer) = &self.phase else {
            return Action::None;
        };
        match offer {
            Offer::UpToDate => Action::None,
            Offer::Update(r) | Offer::Rollback(r) if !self.installed => {
                Action::OpenPage(r.page.clone())
            }
            Offer::Update(r) => self.start(r.clone()),
            Offer::Rollback(_) => {
                self.confirm_open = true;
                Action::None
            }
        }
    }

    /// The user confirmed the rollback.
    pub fn confirm(&mut self) -> Action {
        if !self.confirm_open {
            return Action::None;
        }
        self.confirm_open = false;
        match &self.phase {
            Phase::Found(Offer::Rollback(r)) => self.start(r.clone()),
            _ => Action::None,
        }
    }

    /// The user cancelled the rollback.
    pub fn dismiss(&mut self) {
        self.confirm_open = false;
    }

    fn start(&mut self, r: Release) -> Action {
        self.phase = Phase::Downloading(r.clone());
        Action::Install(r)
    }

    /// The download finished: on success the installer is running.
    pub fn installed(&mut self, result: Result<(), String>) {
        let Phase::Downloading(r) = &self.phase else {
            return;
        };
        self.phase = match result {
            Ok(()) => Phase::Installing(r.clone()),
            Err(e) => Phase::Failed(crate::strings::trf("update.failed", &[("error", &e)])),
        };
    }

    /// The section as text.
    pub fn view(&self) -> UpdateView {
        use crate::strings::{tr, trf};
        let channel = self.settings.channel.name();
        let mut v = UpdateView {
            preview: self.settings.channel == Channel::Preview,
            automatic: self.settings.check_automatically,
            can_check: !self.busy() && self.phase != Phase::Checking,
            confirm_open: self.confirm_open,
            ..UpdateView::default()
        };
        match &self.phase {
            Phase::Idle => v.status = tr("update.never").to_owned(),
            Phase::Checking => v.status = tr("update.checking").to_owned(),
            Phase::Failed(e) => v.status = e.clone(),
            Phase::Found(Offer::UpToDate) => {
                v.status = trf(
                    "update.up_to_date",
                    &[("version", &self.current), ("channel", &channel)],
                );
            }
            Phase::Found(Offer::Update(r)) => {
                v.status = trf(
                    "update.available",
                    &[("version", &r.version), ("channel", &channel)],
                );
                v.badge = trf("update.badge", &[("version", &r.version)]);
                v.action = if self.installed {
                    trf("update.install", &[("version", &r.version)])
                } else {
                    tr("update.open_page").to_owned()
                };
            }
            Phase::Found(Offer::Rollback(r)) => {
                v.status = trf(
                    "update.rollback",
                    &[("current", &self.current), ("version", &r.version)],
                );
                v.action = if self.installed {
                    trf("update.back_to_stable", &[("version", &r.version)])
                } else {
                    tr("update.open_page").to_owned()
                };
                let params: [(&str, &dyn fmt::Display); 2] =
                    [("current", &self.current), ("version", &r.version)];
                v.confirm_title = trf("update.confirm_title", &params);
                v.confirm_body = trf("update.confirm_body", &params);
                v.confirm_ok = trf("update.confirm_ok", &params);
            }
            Phase::Downloading(r) => {
                v.status = trf("update.downloading", &[("version", &r.version)]);
            }
            Phase::Installing(r) => {
                v.status = trf("update.installing", &[("version", &r.version)]);
            }
        }
        if !self.installed
            && let Phase::Found(Offer::Update(r) | Offer::Rollback(r)) = &self.phase
        {
            v.status = format!(
                "{} {}",
                v.status,
                trf("update.portable", &[("version", &r.version)])
            );
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn rel(tag: &str, prerelease: bool) -> Release {
        Release {
            version: v(tag),
            tag: tag.into(),
            prerelease,
            page: String::new(),
            setup_name: format!("reclaim-{}{SETUP_SUFFIX}", &tag[1..]),
            setup_url: "https://example.invalid/setup.exe".into(),
            setup_size: 1,
            sums_url: None,
        }
    }

    #[test]
    fn versions_parse_and_print() {
        assert_eq!(v("v0.4.0").to_string(), "0.4.0");
        assert_eq!(v("0.4.0-preview.12").to_string(), "0.4.0-preview.12");
        assert_eq!(v("1.2.3+build.5").to_string(), "1.2.3");
        for bad in [
            "",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.2.x",
            "1.2.3-",
            "1.2.3-a..b",
            "1.2.3-01",
        ] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn semver_order_with_previews() {
        let order = [
            "0.3.2",
            "0.4.0-preview.1",
            "0.4.0-preview.2",
            "0.4.0-preview.10",
            "0.4.0",
            "0.4.1",
            "0.10.0-preview.1",
            "0.10.0",
            "1.0.0",
        ];
        for w in order.windows(2) {
            assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
        }
        assert!(v("1.0.0-alpha") < v("1.0.0-alpha.1"));
        assert!(v("1.0.0-alpha.1") < v("1.0.0-alpha.beta"));
        assert!(v("1.0.0-beta.11") < v("1.0.0-rc.1"));
        assert_eq!(v("1.0.0+a").cmp(&v("1.0.0+b")), Ordering::Equal);
        assert!(v("0.4.0-preview.1").is_prerelease());
        assert!(!v("0.4.0").is_prerelease());
    }

    #[test]
    fn stable_channel_ignores_previews() {
        let rs = [rel("v0.3.2", false), rel("v0.4.0-preview.1", true)];
        assert_eq!(choose(&rs, &v("0.3.2"), Channel::Stable), Offer::UpToDate);
        assert_eq!(
            choose(&rs, &v("0.3.1"), Channel::Stable),
            Offer::Update(rs[0].clone())
        );
        // A preview tag published without the pre-release mark is still not Stable.
        let unmarked = [rel("v0.3.2", false), rel("v0.4.0-preview.1", false)];
        assert_eq!(
            choose(&unmarked, &v("0.3.2"), Channel::Stable),
            Offer::UpToDate
        );
    }

    #[test]
    fn preview_channel_takes_the_newest_of_both() {
        let rs = [
            rel("v0.3.2", false),
            rel("v0.4.0-preview.2", true),
            rel("v0.4.0-preview.1", true),
        ];
        assert_eq!(
            choose(&rs, &v("0.3.2"), Channel::Preview),
            Offer::Update(rs[1].clone())
        );
        assert_eq!(
            choose(&rs, &v("0.4.0-preview.1"), Channel::Preview),
            Offer::Update(rs[1].clone())
        );
        assert_eq!(
            choose(&rs, &v("0.4.0-preview.2"), Channel::Preview),
            Offer::UpToDate
        );
        // Stable overtook the previews.
        let rs = [rel("v0.4.0", false), rel("v0.4.0-preview.2", true)];
        assert_eq!(
            choose(&rs, &v("0.4.0-preview.2"), Channel::Preview),
            Offer::Update(rs[0].clone())
        );
    }

    #[test]
    fn back_to_stable() {
        let rs = [rel("v0.3.2", false), rel("v0.4.0-preview.2", true)];
        // Preview build, switched to Stable: roll back, after confirmation.
        assert_eq!(
            choose(&rs, &v("0.4.0-preview.2"), Channel::Stable),
            Offer::Rollback(rs[0].clone())
        );
        // A newer Stable is a normal update, not a rollback.
        let rs = [rel("v0.4.0", false), rel("v0.4.0-preview.2", true)];
        assert_eq!(
            choose(&rs, &v("0.4.0-preview.2"), Channel::Stable),
            Offer::Update(rs[0].clone())
        );
        // A Stable build newer than every release is never downgraded.
        assert_eq!(choose(&rs, &v("0.5.0"), Channel::Stable), Offer::UpToDate);
        // No Stable at all: nothing to roll back to.
        let rs = [rel("v0.4.0-preview.2", true)];
        assert_eq!(
            choose(&rs, &v("0.4.0-preview.2"), Channel::Stable),
            Offer::UpToDate
        );
    }

    #[test]
    fn parses_github_answer() {
        let json = r#"[
          {"tag_name":"v0.5.0","draft":true,"prerelease":false,"html_url":"d","assets":[
            {"name":"reclaim-0.5.0-windows-x64-setup.exe","browser_download_url":"https://x/d","size":1}]},
          {"tag_name":"v0.4.0-preview.1","draft":false,"prerelease":true,"html_url":"https://p","assets":[
            {"name":"reclaim-0.4.0-preview.1-windows-x64.zip","browser_download_url":"https://x/z","size":5},
            {"name":"reclaim-0.4.0-preview.1-windows-x64-setup.exe","browser_download_url":"https://x/s","size":7},
            {"name":"SHA256SUMS","browser_download_url":"https://x/sums","size":3}]},
          {"tag_name":"nightly","draft":false,"prerelease":true,"assets":[]},
          {"tag_name":"v0.3.2","draft":false,"prerelease":false,"html_url":"https://s","assets":[
            {"name":"notes.txt","browser_download_url":"https://x/n","size":1}]}
        ]"#;
        let rs = parse_releases(json).unwrap();
        assert_eq!(rs.len(), 1, "draft, bad tag and no installer are skipped");
        let r = &rs[0];
        assert_eq!(r.version, v("0.4.0-preview.1"));
        assert!(r.prerelease);
        assert_eq!(r.setup_url, "https://x/s");
        assert_eq!(r.setup_size, 7);
        assert_eq!(r.sums_url.as_deref(), Some("https://x/sums"));
        assert!(parse_releases("{\"message\":\"rate limited\"}").is_err());

        // `releases/latest` answers one object; it adds the Stable the list page missed.
        let latest = parse_release(
            r#"{"tag_name":"v0.3.2","prerelease":false,"html_url":"https://s","assets":[
              {"name":"reclaim-0.3.2-windows-x64-setup.exe","browser_download_url":"https://x/s2","size":1}]}"#,
        )
        .unwrap();
        assert_eq!(latest.len(), 1);
        let all = merge(rs.clone(), latest.clone());
        assert_eq!(all.len(), 2);
        assert_eq!(merge(all.clone(), latest).len(), 2, "no duplicates");
        assert_eq!(
            choose(&all, &v("0.4.0-preview.1"), Channel::Stable),
            Offer::Rollback(all[1].clone())
        );
    }

    #[test]
    fn checksums() {
        let h = "AB".repeat(32);
        let sums = format!(
            "{h}  reclaim-0.4.0-windows-x64-setup.exe\n{}  reclaim.exe\n",
            "0".repeat(64)
        );
        assert_eq!(
            expected_sha256(&sums, "reclaim-0.4.0-windows-x64-setup.exe"),
            Some(h.to_ascii_lowercase())
        );
        assert_eq!(expected_sha256(&sums, "other.exe"), None);
        assert_eq!(hex(&[0, 0xff, 0x10]), "00ff10");
    }

    #[test]
    fn settings_round_trip_and_tolerance() {
        let dir = std::env::temp_dir().join(format!("reclaim-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(UpdateSettings::load(&dir), UpdateSettings::default());
        let s = UpdateSettings {
            channel: Channel::Preview,
            check_automatically: false,
        };
        s.save(&dir).unwrap();
        assert_eq!(UpdateSettings::load(&dir), s);
        // Unknown keys (a later version) and missing keys (an earlier one) are fine.
        std::fs::write(dir.join(FILE), "channel = \"preview\"\nfuture = 1\n").unwrap();
        let l = UpdateSettings::load(&dir);
        assert_eq!(l.channel, Channel::Preview);
        assert!(l.check_automatically);
        std::fs::write(dir.join(FILE), "channel = \"nightly\"\n").unwrap();
        assert_eq!(UpdateSettings::load(&dir), UpdateSettings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn state_flow_update_and_rollback() {
        let rs = vec![rel("v0.3.2", false), rel("v0.4.0-preview.2", true)];
        let mut st = UpdateState::new(UpdateSettings::default(), "0.4.0-preview.2", true);
        assert_eq!(st.view().status, "Not checked yet.");
        let Action::Check(n) = st.check() else {
            panic!()
        };
        assert!(!st.view().can_check);
        st.checked(n, Ok(rs.clone()));
        assert_eq!(st.phase(), &Phase::Found(Offer::Rollback(rs[0].clone())));
        let view = st.view();
        assert_eq!(view.action, "Back to Stable 0.3.2");
        assert!(view.badge.is_empty(), "a rollback is not advertised");
        // The rollback needs confirmation; cancelling changes nothing.
        assert_eq!(st.act(), Action::None);
        assert!(st.view().confirm_open);
        assert_eq!(
            st.auto_check(),
            Action::None,
            "timer leaves the dialog alone"
        );
        assert!(st.view().confirm_open);
        st.dismiss();
        assert!(!st.view().confirm_open);
        assert_eq!(st.confirm(), Action::None);
        st.act();
        assert_eq!(st.confirm(), Action::Install(rs[0].clone()));
        assert!(st.view().status.starts_with("Downloading Reclaim 0.3.2"));
        assert_eq!(st.check(), Action::None, "no check while downloading");
        st.installed(Err("checksum mismatch".into()));
        assert_eq!(st.view().status, "Update failed: checksum mismatch");

        // Switching to Preview checks at once and drops the older answer.
        let Action::Check(old) = st.check() else {
            panic!()
        };
        let (changed, a) = st.set_channel(Channel::Preview);
        assert!(changed);
        let Action::Check(new) = a else { panic!() };
        st.checked(old, Ok(vec![rel("v9.0.0", false)]));
        assert_eq!(st.phase(), &Phase::Checking);
        st.checked(new, Ok(rs.clone()));
        assert_eq!(st.phase(), &Phase::Found(Offer::UpToDate));
        assert_eq!(st.set_channel(Channel::Preview), (false, Action::None));
    }

    #[test]
    fn state_portable_copy_opens_the_page() {
        let mut r = rel("v0.4.0", false);
        r.page = "https://github.com/messire/reclaim/releases/tag/v0.4.0".into();
        let mut st = UpdateState::new(UpdateSettings::default(), "0.3.2", false);
        let Action::Check(n) = st.check() else {
            panic!()
        };
        st.checked(n, Ok(vec![r.clone()]));
        assert_eq!(st.view().action, "Open release page");
        assert_eq!(st.view().badge, "Update 0.4.0 available");
        assert_eq!(st.act(), Action::OpenPage(r.page.clone()));
        let Action::Check(n) = st.check() else {
            panic!()
        };
        st.checked(n, Err("offline".into()));
        assert_eq!(st.view().status, "Could not check for updates: offline");
    }
}
