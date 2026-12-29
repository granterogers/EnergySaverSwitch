# Adding a power saving button to TrayHub

For whoever works on TrayHub, person or Claude. The owner of both projects wants a button in TrayHub's flyout that does what [Travel Mode](https://github.com/granterogers/EnergySaverSwitch) does. Written for Travel Mode 0.10.0 and TrayHub as of 29 December 2026.

## Recommendation

**Let the button switch the installed Travel Mode. Do not rebuild it inside TrayHub.**

- Pressing a setting is easy. Putting everything back after a crash, a sleep, a dock or a slow radio is the hard part, and it already works and is tested.
- Two programs that both change these settings would each save the other's values as "the user's own". The real ones would be lost. So there must be exactly one.
- It takes one file and a tile. The file is ready: [TravelModeClient.cs](TravelModeClient.cs).

Rebuild it only if TrayHub must work on computers without Travel Mode. See [Rebuilding it](#rebuilding-it).

## What to build

1. Copy `TravelModeClient.cs` into `src/TrayHub.Shell`. It follows TrayHub's rules: `net10.0-windows10.0.26100.0`, warnings as errors, `LibraryImport`, no PowerShell, no WMI. Move its Win32 definitions to `Interop` as `CLAUDE.md` asks.
2. Add `IPowerSavingService` to `TrayHub.Core`, shaped like `IBrightnessService`: a state, `Changed`, `Refresh()` and `SetAsync(bool)` returning an `OperationResult`. Do the work on a `SerialWorker`.
3. Add a view model and a third tile beside Bluetooth and Wi-Fi in `HomePage.xaml`, lit while on.
4. Call `Refresh()` when the flyout opens and from the existing half-second `_liveCheck` timer. Do not poll while the flyout is closed.
5. Offer "Power saving settings", which calls `OpenWindow()`. The tick boxes and the list of costly apps live there, so do not copy them.

| State | Tile | Text |
|---|---|---|
| `NotInstalled` | Dimmed | "Needs Travel Mode", with a link to its page. Do not install anything unasked. |
| `Off` | Off | "Power saving is off" |
| `TurningOn`, `TurningOff` | Busy | "Turning on…", "Putting your settings back…" |
| `On` | Lit | "Power saving is on" |

Give `SetAsync` 40 seconds, because radios are slow. If it returns something other than what was asked, show it inline and keep reading. `TurningOff` after the time limit means Travel Mode is still working on it, not that it failed.

### Things that will catch you out

- **It turns Wi-Fi and Bluetooth off by default.** On the owner's PC, Wi-Fi is also Claude's only connection. Before testing there, warn them, and have them untick Wi-Fi in Travel Mode's settings. A Bluetooth mouse or keyboard stops too.
- **Never read `state.json` with `File.ReadAllText`.** That blocks Travel Mode from replacing the file. It then refuses the change, because it changes nothing it cannot record. Tested both ways. The client opens the file correctly.
- **`active` alone does not mean finished.** It changes before the settings do. The client also looks at the journal.
- **Turning a radio back on may not last.** If the user turns Wi-Fi or Bluetooth on from TrayHub while saving is on, Travel Mode 0.10.0 turns it off again after sleep or a change of screens. Unticking it in Travel Mode's settings is what lasts. Brightness is not affected.
- **Rest "Switch to the strongest Wi-Fi network" while saving is on**, since it scans every minute. Resume it afterwards without changing the saved setting.
- **TrayHub's brightness slider keeps working.** Travel Mode treats a level the user picks as theirs and leaves it there.
- **There will be two tray icons.** The client starts Travel Mode if needed, and it stays running to look after the settings. Windows lets the user hide its icon.
- **Travel Mode shows its own notifications**, including one naming costly apps. Do not add another.
- **Do not turn saving off when TrayHub exits.** Travel Mode owns it.

### Done when

- [ ] On and off from the tile, five times, with Travel Mode's own window agreeing each time
- [ ] The tile follows a change made in Travel Mode's window
- [ ] Works when Travel Mode was not running, and says so when it is not installed
- [ ] Wi-Fi, Bluetooth and brightness are back after off. Radios took about 8 seconds on the owner's laptop
- [ ] TrayHub ended in Task Manager while saving is on: nothing changes, and the tile is right after a restart
- [ ] No extra processor use while the flyout is closed

`tests/trayhub` runs the client against an installed Travel Mode. It passed on a Windows Server virtual machine with 0.10.0: five rounds of on and off in under a second each, checked with `powercfg`, during 28,654 reads of the file. That machine has no battery, Wi-Fi or Bluetooth, so **radios, brightness and `AverageWatts()` through this client are untested**. ARM is untested too.

## How they talk

The client covers this. It is here in case you need more.

- **Requests:** `WM_COPYDATA` to the hidden window of class `TravelMode.Tray.Window`, with `dwData` `0x544D0001` and UTF-8 JSON of up to 4096 bytes. Reply 1 means accepted, not finished. Otherwise try again after 100 ms, up to five times.
- **Useful ones:** `{"activate":"endurance"}` for on, `"restore"` for off, `"look_at_apps"`, `{"close_apps":{"paths":["…"],"force":false}}`, `{"reopen_apps":["…"]}`, `"update"`. All are in [command.rs](../../crates/core/src/command.rs).
- **Average watts:** the same message with `dwData` `0x544D0002`. The reply is milliwatts, or 0 while unknown.
- **State:** `%LOCALAPPDATA%\TravelMode\data\state.json`. Off means `active` is `"normal"` **and** `journal` is empty. Each journal entry has `setting`, `scope`, `target`, `original`, `applied` and `status` (`pending`, `applied`, `released`, `unresolved`). Never write to it.
- **Costly apps:** `apps.json` beside it, written about ten seconds after switching on and removed after switching off.
- **Command line:** `travelmode.exe --on`, `--restore`, `--status`. With the tray running, these return before the work is done. Without it, `--on` leaves out the refresh rate, unless confirmed before, and slower background apps. Prefer the client.

## Rebuilding it

Only for a TrayHub that stands alone. Then it must refuse to run while Travel Mode is installed. Port [engine.rs](../../crates/core/src/engine.rs) and its [tests](../../crates/core/tests/engine.rs) **first**, then the settings one at a time.

**The order that keeps the user's settings safe:** read all originals, save them and flush to disk, change, read back, save the result. If saving fails, change nothing. When restoring, put a value back only if it is still the one you set. Keep whatever could not be restored and retry at start, after sleep and when screens change.

### What it sets

All of these are saved per power source, except the last four.

| Setting | Value | Subgroup / setting |
|---|---|---|
| Power mode | Best power efficiency | `PowerSetUserConfiguredACPowerMode` and `…DC…`, `961cc777-2547-4f9d-8174-7d86181b8a7a` |
| Energy Saver starts at | 100% | `de830923-a562-41af-a086-e3a2c6bad2da` / `e69653ca-cf7f-4f05-aa73-cb833fa90ad4` |
| Energy preference | 100 | processor / `36687f9e-e3a5-4dbf-b1dc-15eb381c6863`, and `…6864` for performance cores |
| Turbo | 0, off | processor / `be337238-0d82-4146-a960-4f3749d470c7` |
| Cores for long tasks | 4, efficient first | processor / `93b8b6dc-0698-4d1c-9ee4-0644e900c85d` |
| Cores for short tasks | 4, efficient first | processor / `bae08b81-2d5e-4688-ad6a-13243356654b` |
| PCI Express link power | 2, maximum | `501a4d13-42af-4429-9fd1-a8218c268e20` / `ee12f906-d277-404b-b6da-e5fa1a576df5` |
| Wi-Fi power saving | 3, maximum | `19cbb8fa-5279-450e-9fac-8a3d5fedd0c1` / `12bbebe6-58d6-4636-95bb-3217ef867c1a` |
| Display off | At most 60 s | `7516b95f-f776-4464-8c53-06167f40cc99` / `3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e` |
| Brightness | At most 30% | TrayHub's `BrightnessService` |
| Refresh rate | At most 48 Hz | `ChangeDisplaySettingsExW`, built-in screen only |
| Wi-Fi and Bluetooth | Off | `Windows.Devices.Radios` |
| Background apps | Efficiency mode | `SetProcessInformation`, `ProcessPowerThrottling` |

The processor subgroup is `54533251-82be-4824-96c1-47b60b740d00`. "At most" matters: never make a screen brighter or a timeout longer.

### What we learned the hard way

- **Edit the active power plan.** Do not make a second one: on Modern Standby laptops, power mode works only with Balanced and plans based on it. After writing values, activate the same plan again or nothing happens.
- **There is no official Energy Saver switch.** The 100% threshold is the nearest thing, and Windows decides when to act on it.
- **Radios answer before they have switched.** Read the state until it really changes, for 2.5 seconds, and ask up to four times. We took the early answer for a refusal once, forgot the original, and Wi-Fi stayed off. TrayHub's two `SetRadioAsync` methods trust that early answer today.
- **Windows can undo a brightness change a second later.** Watch it for four seconds and set it again.
- **A new refresh rate needs a "does this look right?" question** that goes back after 15 seconds. Ask once per rate.
- **Efficiency mode must skip** the app in front, apps playing sound, everything belonging to either, the Windows folder, security and manufacturer software, and apps that chose a mode themselves.
- **Watching the graphics chip can keep it awake.** Look for ten seconds in a separate short-lived process, never all the time.
- **Windows gives no watts per app** without administrator rights. The list of costly apps is an estimate, so call it one. Close apps the way their X does, and force only after a second, explicit click.
- **One switch won.** Profiles, then a slider, were both "way too complicated" for the owner.

### Never

Administrator rights, drivers, undervolting or processor registers. Disabling the graphics chip, sleep support, antivirus, updates or manufacturer services. Pausing apps, or closing them unasked. Changing what the lid does: the owner asked for that to stay with Windows. Claiming savings nobody measured.

## What it saves

Measured on the owner's laptop, a 16-inch workstation with a second graphics chip. Expect other numbers elsewhere.

| Test | Off | On |
|---|---|---|
| Version 0.2, alternating for an hour | 24.5 W | 19.7 W |
| Version 0.9.1, short sample | 26.3 W | 19.8 W |
| Version 0.10.0, short sample | 29.9 W | 27.4 W |
| Saving on, before and after closing a few always-running apps | 20.7 to 24.2 W | 17.4 W |

Only the first is a careful test. The last row matters most: closing a few heavy apps saved about as much as all the settings together, so keep that list easy to reach.
