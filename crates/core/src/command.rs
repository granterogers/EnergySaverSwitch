//! Requests sent from the settings window or command line to the tray.
use serde::{Deserialize, Serialize};

pub const WINDOW_CLASS: &str = "TravelMode.Tray.Window";
/// Marks our WM_COPYDATA payloads.
pub const MESSAGE_TAG: usize = 0x544D_0001;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    /// Configuration changed on disk.
    Reload,
    Activate(String),
    Portable(bool),
    PauseAutomation(bool),
    BoostMinutes(u32),
    EndBoost,
    Restore,
    /// Restore and exit, used by the uninstaller.
    RestoreAndQuit,
}
