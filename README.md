# Travel Mode

A Windows 11 tray utility that switches a laptop between its normal settings and energy-saving travel profiles, then puts the originals back.

- **One click from the tray.** Normal Mode, two Travel profiles and any number of your own.
- **Your settings come back.** Every original is saved before anything changes, and survives crashes and restarts. Changes you make yourself while travelling are kept.
- **Works on a power bank.** Portable power mode keeps saving energy when Windows thinks it is on a wall charger.
- **No administrator rights, no network, no telemetry.**

Status: 0.1.0. Tried on one physical laptop, where the Balanced profile applied and restored cleanly. No energy saving has been measured yet. See [what has been verified](docs/decisions.md#what-has-been-verified) before relying on it.

## Install

Run `TravelMode-0.1.0-setup.exe`, or unzip the portable version anywhere. Both are produced by the Windows workflow. They are not code-signed, so Windows SmartScreen may warn, and a managed computer may block them until its administrators approve.

## Command line

Open a terminal in the program folder. PowerShell needs `.\` in front, and `| Out-Host` makes it wait for the output:

```
.\travelmode.exe --status | Out-Host
```

```
travelmode --status      Show what this computer supports. Changes nothing.
travelmode --apply ID    normal, balanced, endurance or custom-N
travelmode --restore     Put the original settings back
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
| `crates/core` | Profiles, restoration journal, runtime estimate and rules. No Windows code. |
| `crates/win` | Documented Windows interfaces |
| `crates/tray` | `travelmode.exe`, the tray icon and command line |
| `crates/settings` | `travelmode-settings.exe`, which runs only while its window is open |
| `docs` | [Decisions](docs/decisions.md), [testing](docs/testing.md), [recovery](docs/recovery.md) |
