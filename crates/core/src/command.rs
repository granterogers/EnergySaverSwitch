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
    /// Look for a newer version now.
    Update,
    /// Restore and exit, used by the uninstaller.
    RestoreAndQuit,
}

/// A payload with this tag asks for the tray's smoothed discharge in
/// milliwatts. The reply is the number, or 0 while it is unknown.
pub const AVERAGE_TAG: usize = 0x544D_0002;

/// Titles of our windows. The panel's differs from the tray's hidden window.
pub const PANEL_TITLE: &str = "Travel Mode panel";
pub const SETTINGS_TITLE: &str = "Travel Mode settings";
