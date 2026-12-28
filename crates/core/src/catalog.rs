//! Every setting Travel Mode can change, with its documentation.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingId {
    EnergySaverThreshold,
    ProcessorEpp,
    ProcessorEppClass1,
    ProcessorMax,
    ProcessorMaxClass1,
    ProcessorMin,
    ProcessorBoost,
    ProcessorCooling,
    CoreParkingMin,
    PcieLinkPower,
    DisplayTimeout,
    AdaptiveBrightness,
    WifiPowerSaving,
    UsbSelectiveSuspend,
    SleepTimeout,
    HibernateTimeout,
    LidAction,
    PowerMode,
    Brightness,
    RefreshRate,
    WifiRadio,
    BluetoothRadio,
    MobileRadio,
    ProcessEfficiency,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Power,
    Processor,
    Graphics,
    Display,
    Connectivity,
    Background,
    Peripherals,
    Sleep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// min, max, sensible starting point
    Percent(u32, u32, u32),
    Seconds(&'static [u32]),
    Options(&'static [(u32, &'static str)]),
    /// Percentage that may be capped or reduced relative to the original.
    Brightness,
    /// Hertz; the choices come from the display.
    RefreshRate,
    /// Not directly editable in a profile (managed through a list of apps).
    Internal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mechanism {
    /// Documented Windows power setting: subgroup and setting GUIDs.
    Scheme(u128, u128),
    UserPowerMode,
    MonitorBrightness,
    DisplayMode,
    Radio,
    ProcessQos,
}

pub struct SettingDef {
    pub id: SettingId,
    pub category: Category,
    pub name: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    pub mechanism: Mechanism,
}

const CPU: u128 = 0x54533251_82be_4824_96c1_47b60b740d00;
const VIDEO: u128 = 0x7516b95f_f776_4464_8c53_06167f40cc99;
const SLEEP: u128 = 0x238c9fa8_0aad_41ed_83f4_97be242c8f20;

pub const POWER_MODES: &[(u32, &str)] = &[
    (0, "Best power efficiency"),
    (1, "Balanced"),
    (2, "Best performance"),
];
const ON_OFF: &[(u32, &str)] = &[(0, "Off"), (1, "On")];
const DISPLAY_SECS: &[u32] = &[30, 60, 120, 180, 300, 600, 900, 1800, 0];
const SLEEP_SECS: &[u32] = &[120, 180, 300, 600, 900, 1800, 3600, 7200, 14400, 0];

macro_rules! def {
    ($id:ident, $cat:ident, $name:literal, $kind:expr, $mech:expr, $help:literal) => {
        SettingDef {
            id: SettingId::$id,
            category: Category::$cat,
            name: $name,
            help: $help,
            kind: $kind,
            mechanism: $mech,
        }
    };
}

/// Ordered as applied. Scheme values come first and the power mode after them,
/// so re-activating the scheme cannot disturb the chosen mode.
pub static CATALOG: &[SettingDef] = &[
    def!(EnergySaverThreshold, Power, "Energy Saver starts at", Kind::Percent(0, 100, 100),
        Mechanism::Scheme(0xde830923_a562_41af_a086_e3a2c6bad2da, 0xe69653ca_cf7f_4f05_aa73_cb833fa90ad4),
        "Battery level at which Windows turns Energy Saver on by itself. Windows decides when to act on it, and some laptops do not switch it on straight away. While it is on, Windows also dims the display."),
    def!(ProcessorEpp, Processor, "Energy preference", Kind::Percent(0, 100, 70),
        Mechanism::Scheme(CPU, 0x36687f9e_e3a5_4dbf_b1dc_15eb381c6863),
        "How strongly the processor favours efficiency over speed. Higher saves more. Windows may use its own value while a power mode other than Balanced is selected."),
    def!(ProcessorEppClass1, Processor, "Energy preference, performance cores", Kind::Percent(0, 100, 70),
        Mechanism::Scheme(CPU, 0x36687f9e_e3a5_4dbf_b1dc_15eb381c6864),
        "The same preference for the faster core type on hybrid processors. Has no effect on processors with a single core type."),
    def!(ProcessorMax, Processor, "Maximum performance", Kind::Percent(30, 100, 90),
        Mechanism::Scheme(CPU, 0xbc5038f7_23e0_4960_96da_33abaf5935ec),
        "Upper limit on processor performance. Lower limits reduce peak power, but long tasks may use more energy overall because they take longer."),
    def!(ProcessorMaxClass1, Processor, "Maximum performance, performance cores", Kind::Percent(30, 100, 90),
        Mechanism::Scheme(CPU, 0xbc5038f7_23e0_4960_96da_33abaf5935ed),
        "The same limit for the faster core type on hybrid processors."),
    def!(ProcessorMin, Processor, "Minimum performance", Kind::Percent(0, 100, 5),
        Mechanism::Scheme(CPU, 0x893dee8e_2bef_41e0_89c6_b55d0929964c),
        "Lowest performance the processor may drop to. Most laptops already use a low value, so there is rarely anything to gain."),
    def!(ProcessorBoost, Processor, "Boost behaviour", Kind::Options(&[(0, "Off"), (1, "On"), (2, "Aggressive"), (3, "Efficient"), (4, "Efficient and aggressive")]),
        Mechanism::Scheme(CPU, 0xbe337238_0d82_4146_a960_4f3749d470c7),
        "Controls short bursts above base speed. Turning boost off cuts power peaks and noticeably slows demanding work."),
    def!(ProcessorCooling, Processor, "Cooling preference", Kind::Options(&[(0, "Slow down first"), (1, "Fan first")]),
        Mechanism::Scheme(CPU, 0x94d3a615_a899_4ac5_ae2b_e4d8f634367f),
        "Whether Windows slows the processor before raising fan speed. Many laptops manage this in firmware and ignore it."),
    def!(CoreParkingMin, Processor, "Minimum active cores", Kind::Percent(0, 100, 10),
        Mechanism::Scheme(CPU, 0x0cc5b647_c1df_4637_891a_dec35c318583),
        "Share of cores kept awake. Windows normally manages this well, so leave it unchanged unless you have measured a benefit."),
    def!(PcieLinkPower, Peripherals, "PCI Express link power", Kind::Options(&[(0, "Off"), (1, "Moderate savings"), (2, "Maximum savings")]),
        Mechanism::Scheme(0x501a4d13_42af_4429_9fd1_a8218c268e20, 0xee12f906_d277_404b_b6da_e5fa1a576df5),
        "Lets idle internal links, such as storage and graphics, rest. Adds a very small delay when they wake."),
    def!(DisplayTimeout, Display, "Turn display off after", Kind::Seconds(DISPLAY_SECS),
        Mechanism::Scheme(VIDEO, 0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e),
        "Idle time before the screen switches off. Films keep playing: video players ask Windows to keep the screen on."),
    def!(AdaptiveBrightness, Display, "Adaptive brightness", Kind::Options(ON_OFF),
        Mechanism::Scheme(VIDEO, 0xfbd9aa66_9553_4097_ba44_ed6e9d65eab8),
        "Lets a light sensor adjust the screen. Has no effect without a sensor and can override the brightness chosen here."),
    def!(WifiPowerSaving, Connectivity, "Wi-Fi power saving", Kind::Options(&[(0, "Maximum performance"), (1, "Low"), (2, "Medium"), (3, "Maximum savings")]),
        Mechanism::Scheme(0x19cbb8fa_5279_450e_9fac_8a3d5fedd0c1, 0x12bbebe6_58d6_4636_95bb_3217ef867c1a),
        "Wi-Fi stays connected but the adapter rests between transfers. High levels can add delay to calls on weak networks."),
    def!(UsbSelectiveSuspend, Peripherals, "USB selective suspend", Kind::Options(ON_OFF),
        Mechanism::Scheme(0x2a737441_1930_4402_8d77_b2bebba308a3, 0x48e6b7a6_50f5_4782_a5d4_53bb8f07e226),
        "Lets idle USB devices rest individually. Usually already on. Turn it off only if an accessory misbehaves."),
    def!(SleepTimeout, Sleep, "Sleep after", Kind::Seconds(SLEEP_SECS),
        Mechanism::Scheme(SLEEP, 0x29f6c1db_86da_48c5_9fdb_f2b67b1f44da),
        "Idle time before the computer sleeps. Downloads and calls that ask Windows to stay awake are respected."),
    def!(HibernateTimeout, Sleep, "Hibernate after", Kind::Seconds(SLEEP_SECS),
        Mechanism::Scheme(SLEEP, 0x9d7815a6_7ee4_497e_8888_515a05f02364),
        "Idle time before saving everything to disk and powering off fully. Avoids the battery drain of long periods of Modern Standby."),
    def!(LidAction, Sleep, "Closing the lid", Kind::Options(&[(0, "Does nothing"), (1, "Sleeps"), (2, "Hibernates"), (3, "Shuts down")]),
        Mechanism::Scheme(0x4f971e89_eebd_4455_a8de_9e59040e7347, 0x5ca83367_6e45_459f_a27b_476b1d01c936),
        "Hibernate suits a laptop going into a bag for hours. It takes longer to resume than sleep."),
    def!(PowerMode, Power, "Windows power mode", Kind::Options(POWER_MODES),
        Mechanism::UserPowerMode,
        "The same power mode as in Windows Settings, held separately for battery and external power. Energy Saver can override it."),
    def!(Brightness, Display, "Brightness", Kind::Brightness,
        Mechanism::MonitorBrightness,
        "Built-in display only. A limit never raises a screen that is already dimmer."),
    def!(RefreshRate, Display, "Refresh rate", Kind::RefreshRate,
        Mechanism::DisplayMode,
        "Built-in display only, limited to rates it reports at the current resolution. You confirm the change or it reverts after 15 seconds."),
    def!(WifiRadio, Connectivity, "Wi-Fi", Kind::Options(ON_OFF), Mechanism::Radio,
        "Turning Wi-Fi off disconnects calls, VPN and sync. Power Saving leaves it alone unless you choose otherwise."),
    def!(BluetoothRadio, Connectivity, "Bluetooth", Kind::Options(ON_OFF), Mechanism::Radio,
        "Turning Bluetooth off disconnects headphones, mice and keyboards."),
    def!(MobileRadio, Connectivity, "Mobile broadband", Kind::Options(ON_OFF), Mechanism::Radio,
        "For laptops with a built-in cellular modem."),
    def!(ProcessEfficiency, Background, "App efficiency mode", Kind::Internal, Mechanism::ProcessQos,
        "Asks Windows to run chosen background apps on efficient cores and clock speeds."),
];

impl SettingId {
    pub fn def(self) -> &'static SettingDef {
        CATALOG
            .iter()
            .find(|d| d.id == self)
            .expect("every setting is in the catalogue")
    }
    /// Does Windows store separate battery and external-power values?
    pub fn is_scoped(self) -> bool {
        matches!(
            self.def().mechanism,
            Mechanism::Scheme(..) | Mechanism::UserPowerMode
        )
    }
    /// The hardware may round to its nearest level.
    pub fn is_approximate(self) -> bool {
        self == SettingId::Brightness
    }
    pub fn describe(self, value: u32) -> String {
        match self.def().kind {
            Kind::Percent(..) | Kind::Brightness => format!("{value}%"),
            Kind::Seconds(_) => seconds_label(value),
            Kind::Options(o) => o
                .iter()
                .find(|(v, _)| *v == value)
                .map_or_else(|| format!("Value {value}"), |(_, n)| (*n).into()),
            Kind::RefreshRate => format!("{value} Hz"),
            Kind::Internal => match value {
                0 => "Managed by Windows".into(),
                1 => "Efficiency".into(),
                _ => "Managed by the app".into(),
            },
        }
    }
    pub fn is_valid(self, value: u32) -> bool {
        match self.def().kind {
            Kind::Percent(lo, hi, _) => (lo..=hi).contains(&value),
            Kind::Brightness => value <= 100,
            Kind::Seconds(_) => value <= 86_400,
            Kind::Options(o) => o.iter().any(|(v, _)| *v == value),
            Kind::RefreshRate => (20..=1000).contains(&value),
            Kind::Internal => value <= 1,
        }
    }
}

pub fn seconds_label(s: u32) -> String {
    match s {
        // Windows stores zero for never, but some computers use a huge number.
        s if s == 0 || s >= 0x7FFF_FFFF => "Never".into(),
        s if s % 3600 == 0 => plural(s / 3600, "hour"),
        s if s % 60 == 0 => plural(s / 60, "minute"),
        s => plural(s, "second"),
    }
}
fn plural(n: u32, unit: &str) -> String {
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// Things Windows offers no supported setter for. We open the right page.
pub struct Guided {
    pub category: Category,
    pub name: &'static str,
    pub help: &'static str,
    pub uri: &'static str,
}
pub static GUIDED: &[Guided] = &[
    Guided { category: Category::Power, name: "Energy Saver while plugged in", uri: "ms-settings:powersleep",
        help: "Windows has no supported way for apps to switch Energy Saver on directly. Use Windows Settings to keep it on with a power bank." },
    Guided { category: Category::Graphics, name: "Choose graphics per app", uri: "ms-settings:display-advancedgraphics",
        help: "Set apps to Power saving to keep them on integrated graphics. Restart an app for its change to take effect." },
    Guided { category: Category::Display, name: "HDR, dynamic refresh rate and content brightness", uri: "ms-settings:display",
        help: "Shown by Windows only if your display supports them." },
    Guided { category: Category::Background, name: "Startup apps", uri: "ms-settings:startupapps",
        help: "Stopping an app from starting saves more than slowing it down." },
];

/// Processes we never touch, whatever the user types.
pub static PROTECTED_PROCESSES: &[&str] = &[
    "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe",
    "lsass.exe", "svchost.exe", "dwm.exe", "explorer.exe", "fontdrvhost.exe", "sihost.exe",
    "audiodg.exe", "msmpeng.exe", "mpdefendercoreservice.exe", "nissrv.exe", "mssense.exe",
    "sensendr.exe", "securityhealthservice.exe", "securityhealthsystray.exe", "smartscreen.exe",
    "csfalconservice.exe", "sentinelagent.exe", "ccmexec.exe", "trustedinstaller.exe",
    "microsoft.management.services.intunewindowsagent.exe", "tiworker.exe", "usoclient.exe",
    "narrator.exe", "magnify.exe", "osk.exe", "ctfmon.exe", "travelmode.exe", "travelmode-settings.exe",
];

pub fn is_protected_process(exe: &str) -> bool {
    let e = exe.trim().to_ascii_lowercase();
    e.is_empty() || PROTECTED_PROCESSES.contains(&e.as_str()) || e.starts_with("dell")
}
