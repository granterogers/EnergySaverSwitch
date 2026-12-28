use crate::catalog::SettingId;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Which power source a value belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    External,
    Battery,
    /// The setting has a single value that is not split by power source.
    Device,
}

/// Identifies one physical value: a setting, on one power source, on one
/// power scheme / display / radio / process.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Key {
    pub setting: SettingId,
    pub scope: Scope,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "detail")]
pub enum BackendError {
    /// This computer has no such control.
    Unsupported,
    /// Group Policy, MDM or missing rights prevent the change.
    Denied,
    /// The device, scheme or process no longer exists or is disconnected.
    Gone,
    Failed(String),
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("Not supported on this computer"),
            Self::Denied => f.write_str("Blocked by policy or permissions"),
            Self::Gone => f.write_str("Device is no longer available"),
            Self::Failed(e) => write!(f, "Failed: {e}"),
        }
    }
}

/// Everything the engine needs from the operating system.
pub trait Backend {
    /// Current targets for a setting (active scheme, displays, radios...).
    fn targets(&self, setting: SettingId) -> Result<Vec<String>, BackendError>;
    fn read(&self, key: &Key) -> Result<u32, BackendError>;
    fn write(&self, key: &Key, value: u32) -> Result<(), BackendError>;
    /// Makes batched power-scheme writes effective.
    fn commit(&self) -> Result<(), BackendError> {
        Ok(())
    }
    /// Windows dims the panel while Energy Saver is on. That is not a user edit.
    fn energy_saver_active(&self) -> bool {
        false
    }
    /// Let a quarter of a second pass while Windows settles.
    fn pause(&self) {}
    /// Give Windows a moment to leave Energy Saver after its threshold changed.
    fn wait_for_energy_saver_off(&self) {}
    /// Running instances of an executable, as `pid:created:name` targets.
    fn processes(&self, _exe: &str) -> Vec<String> {
        Vec::new()
    }
}
