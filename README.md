# Travel Mode

A Windows 11 tray utility with one job: save as much power as you choose, then put your own settings back.

- **Left-click the tray icon** for a slider from Off to Maximum. It lists what each position changes, and nothing happens until you confirm.
- **Right-click, Settings** to edit each profile: Light, Medium, Strong and Maximum. Maximum also turns Wi-Fi and Bluetooth off unless you change it.
- **Films keep playing.** The screen stays on while a video player asks for it.
- **Your settings come back.** Every original is saved before anything changes, and survives crashes and restarts. Changes you make yourself while travelling are kept.
- **Works on a power bank.** Portable power mode keeps saving energy when Windows thinks it is on a wall charger.
- **No administrator rights, no telemetry.** It contacts only GitHub, to look for new versions, and that can be switched off.

Status: 0.6.0. Tried on one physical laptop, where version 0.1 changed and restored power mode, screen timeout and brightness cleanly. No energy saving has been measured yet. See [what has been verified](docs/decisions.md#what-has-been-verified) before relying on it.

## Install

Run `TravelMode-0.6.0-setup.exe`, or unzip the portable version anywhere. Both are produced by the Windows workflow. They are not code-signed, so Windows SmartScreen may warn, and a managed computer may block them until its administrators approve.

## Command line

Open a terminal in the program folder. PowerShell needs `.\` in front, and `| Out-Host` makes it wait for the output:

```
.\travelmode.exe --status | Out-Host
```

```
travelmode --status      Show what this computer supports. Changes nothing.
travelmode --on          Switch Power Saving on
travelmode --restore     Switch it off and put the original settings back
travelmode --quit        Restore and stop the tray icon
```

If something goes wrong, see [recovery](docs/recovery.md).

## Build

On Windows with Rust installed:

```
cargo test
cargo build --release
powershell packaging/package.ps1 -Bin target/release
```

`cargo test` changes no power settings. The live tests do, and run only where `TM_LIVE_TESTS=1` is set. Never set that on a computer you use. On Linux and macOS `cargo run -p tm-settings` shows the settings window with a simulated laptop.

## Layout

| Folder | Contents |
|---|---|
| `crates/core` | The Power Saving settings, restoration journal, runtime estimate and rules. No Windows code. |
| `crates/win` | Documented Windows interfaces |
| `crates/tray` | `travelmode.exe`, the tray icon and command line |
| `crates/settings` | `travelmode-settings.exe`, which runs only while its window is open |
| `docs` | [Decisions](docs/decisions.md), [testing](docs/testing.md), [recovery](docs/recovery.md) |
