# Travel Mode

A Windows 11 tray utility with one job: save as much power as you choose, then put your own settings back.

- **Click the tray icon** for one switch: Normal or Power saving.
- **The gear** rolls up tick boxes for what the switch does: Wi-Fi off, Bluetooth off, a dimmer screen, slower background apps and so on. Sleep when idle starts unticked.
- **Costly apps.** Once it is on, it watches for ten seconds and lists up to five apps that probably use the most power. It closes only those you tick, remembers them for next time, and offers to open them again when you switch it off.
- **Films keep playing.** The screen stays on while a video player asks for it.
- **Your settings come back.** Every original is saved before anything changes, and survives crashes and restarts. Changes you make yourself while travelling are kept.
- **Works on a power bank.** It saves energy when plugged in too.
- **No administrator rights, no telemetry.** It contacts only GitHub, to look for new versions, and setting `"auto_update": false` in `config.json` stops that.

Status: 0.10.0. Tried on one physical laptop, where everything it changed came back. In one hour-long test there, version 0.2 drew 19.7 W instead of 24.5 W, about 20% less. Later versions have had only short measurements. See [what has been verified](docs/decisions.md#what-has-been-verified) before relying on it.

## Install

Run `TravelMode-0.10.0-setup.exe`, or unzip the portable version anywhere. Both are produced by the Windows workflow. They are not code-signed, so Windows SmartScreen may warn, and a managed computer may block them until its administrators approve.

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

`cargo test` changes no power settings. The live tests do, and run only where `TM_LIVE_TESTS=1` is set. Never set that on a computer you use. On Linux and macOS `cargo run -p tm-settings` shows the window with a simulated laptop.

## Layout

| Folder | Contents |
|---|---|
| `crates/core` | The Power Saving settings, restoration journal, runtime estimate and rules. No Windows code. |
| `crates/win` | Documented Windows interfaces |
| `crates/tray` | `travelmode.exe`, the tray icon and command line |
| `crates/settings` | `travelmode-settings.exe`, which runs only while its window is open |
| `docs` | [Decisions](docs/decisions.md), [testing](docs/testing.md), [recovery](docs/recovery.md), [using it from TrayHub](docs/trayhub/README.md) |
