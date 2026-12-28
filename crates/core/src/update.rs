//! Finding out whether a newer version has been published.
use serde::{Deserialize, Serialize};

/// Folder with the current installer and `latest.json`, on the default branch.
const BASE: &str = "https://raw.githubusercontent.com/granterogers/EnergySaverSwitch/HEAD/download/";
pub const MANIFEST: &str = "latest.json";
pub const EVERY_SECONDS: u64 = 6 * 3600;
pub const RETRY_SECONDS: u64 = 900;
pub const MAX_INSTALLER: usize = 64 << 20;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub sha256: String,
}

/// Remembers an installation, so that one that fails is not repeated all day
/// and one that worked is announced once.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Attempt {
    pub version: String,
    pub at: u64,
    pub announced: bool,
}

/// Tests may serve files from this computer. Nothing else can be redirected.
pub fn base() -> String {
    std::env::var("TRAVELMODE_UPDATE_BASE").ok().filter(|b| b.starts_with("http://127.0.0.1:")).unwrap_or_else(|| BASE.into())
}

fn numbers(v: &str) -> Option<[u32; 3]> {
    let mut out = [0; 3];
    let mut parts = v.split('.');
    for n in &mut out {
        let p = parts.next()?;
        *n = p.parse().ok().filter(|_| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()))?;
    }
    parts.next().is_none().then_some(out)
}

impl Release {
    pub fn parse(bytes: &[u8]) -> Option<Release> {
        let r: Release = serde_json::from_slice(bytes).ok()?;
        let hex = r.sha256.len() == 64 && r.sha256.bytes().all(|b| b.is_ascii_hexdigit());
        (hex && numbers(&r.version).is_some()).then_some(r)
    }
    pub fn newer_than(&self, version: &str) -> bool {
        numbers(&self.version) > numbers(version)
    }
    /// Built from the version alone, so the file cannot name another place.
    pub fn file(&self) -> String {
        format!("TravelMode-{}-setup.exe", self.version)
    }
    pub fn matches(&self, digest: &[u8]) -> bool {
        digest.iter().map(|b| format!("{b:02x}")).collect::<String>().eq_ignore_ascii_case(&self.sha256)
    }
}

impl Attempt {
    pub fn blocks(&self, r: &Release, now: u64) -> bool {
        self.version == r.version && now.saturating_sub(self.at) < 24 * 3600
    }
}
