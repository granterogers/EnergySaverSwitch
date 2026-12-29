# Implementation decisions

## Technology

Two small Rust programs.

| Option | Verdict |
|---|---|
| **Rust, native tray, separate egui window** | Chosen. The tray needs no UI framework, and closing the settings window ends its process, so nothing of it stays in memory. |
| Tauri 2 | WebView2 adds several processes while settings are open, for no functional gain. |
| C# with WPF or WinUI 3 | Good controls, but a .NET runtime would stay loaded in the tray all day. |

The window draws with DirectX 12 and asks for the integrated GPU, so opening it should not wake a dedicated one.

## How settings are changed

- **Power plan values are edited in the active plan.** On Modern Standby computers Windows ties the power mode to Balanced or plans derived from it, and a second plan would leave the user's own one behind. Every original value is journaled.
- **Power mode** uses `PowerSetUserConfiguredACPowerMode` and its DC twin, looked up at run time.
- **Energy Saver** has no documented on/off call. Travel Mode sets the documented automatic battery threshold instead. A threshold of 100% did not switch it on within 12 seconds on the one laptop tried. The settings that force it on need administrator rights, so Travel Mode does not use them.
- **One switch.** Versions 0.1 to 0.7 offered several profiles, then a slider with levels, and a large settings window. All of that was more than people wanted. There is now one window with a switch, and tick boxes for what it does. Every setting it changes is one of those boxes, so nothing happens unseen. It starts from what the slider called Maximum.
- **One value per setting, two power sources.** Power Saving applies to battery and external power, or to battery only. Portable power mode overrides the second choice.
- **"At most" is the default for brightness and timeouts**, so it never makes a screen brighter or a timeout longer.

- **Slower background apps** use Windows efficiency mode (EcoQoS). Left alone: the app in front, apps with an active sound stream, every process belonging to either, everything in the Windows folder, protected and Dell processes, and anything with more rights than Travel Mode. An app that sets its own mode keeps it. Windows announces a change of the app in front, so there is no polling for that. New apps are picked up with the battery sample.
- **Refresh rate.** 48 Hz if the panel offers it. The first time, a dialog asks whether the screen looks right and goes back after 15 seconds without an answer. The confirmed rate is remembered.
- **Efficient cores first** sets `SCHEDPOLICY` and `SHORTSCHEDPOLICY` to "prefer efficient processors". The tests check both identifiers against the names Windows gives them.
- **Costly apps.** Windows gives no power use per app without administrator rights, so the list is sorted by processor time, load on the graphics engines and memory held on the dedicated chip. The weights are a judgement, not a measurement. Closing sends the visible windows the same message as their X, so unsaved work is asked about. Ending an app needs a second click under a warning. Windows, protected and Dell programs never appear. A program counts as part of another only if it has the same name, lies in its folder or shows web content for it, so ending a launcher does not end what it launched. Store apps start again by their Windows name, others from their file, without the arguments they had.
- **Sleep when idle** is off by default because it interrupts downloads and long jobs.

- **The window is exactly as big as what shows.** Up to 0.9.0 it kept its full height with the upper part hidden, and tools that outline windows drew a frame around nothing. It now grows just before the list rolls up and shrinks once it is gone. Both mouse buttons on the tray icon open it, so there is no separate menu.

## Restoration

1. Read all originals. 2. Save them with the intended values and flush to disk. 3. Change. 4. Read back. 5. Save the outcome.

If step 2 fails, nothing is changed. After a crash, a current value equal to the intended or applied one is ours and is restored. Any other value is the user's and is kept. Editing the mode while it is on keeps the first originals. While Energy Saver is on, a dimmer screen is not treated as a user change.

This is best effort across several Windows interfaces, not an atomic transaction. Anything that cannot be restored stays in the journal, is shown, and is retried at start, after sleep and when displays change.

## Left out on purpose

| Feature | Reason |
|---|---|
| Disabling a GPU, or power caps | Can break displays, docks and running work |
| Changing another app's GPU | No official interface. Use Windows Settings. |
| Constant GPU monitoring | Can keep the GPU awake. A helper process looks for ten seconds when saving is switched on, and once a minute while the window is open. |
| Dell, Lenovo and other thermal modes, keyboard backlight | No public interface verified for the target model |
| HDR, dynamic refresh rate, content brightness, colour theme | Use Windows Settings |
| External display brightness | Needs DDC/CI, which is unreliable through docks |
| Detecting a power bank or USB-C wattage | No documented interface for ordinary apps. Shown as "source type unknown". |
| Pausing apps, or closing them unasked | Risks losing work. Efficiency mode is used, and closing is a choice. |
| OmniCorrect integration | Its configuration interface has not been examined. |
| MSR, undervolting, drivers, elevation | Out of scope by requirement |

## What has been verified

Automatically, on every push, on Windows Server and Windows 11 virtual machines:

- Reading, changing, verifying and restoring power mode and plan values, cross-checked with `powercfg`
- Keeping a change made with another tool
- Efficiency mode on a real process, including after it ends
- Killing the tray while Power Saving is on, then restoring
- Installing, upgrading and uninstalling without administrator prompts
- Idle processor use and memory of the tray

With a simulated laptop: a crash before every single write, denied, unsupported and silently ignored changes, missing devices, damaged files, battery arithmetic and rules.

On one physical Windows 11 laptop: reading every supported setting, and changing and restoring them, including Wi-Fi, Bluetooth and the refresh rate, which took about 8 seconds in all. [Measured savings](trayhub/README.md#what-it-saves).

**Not verified:** what each setting saves on its own, whether processor preferences take effect while a power mode other than Balanced is chosen, Modern Standby drain, and coexistence with Dell Optimizer.

**Known fault in 0.10.0:** Wi-Fi or Bluetooth turned back on by hand while saving is on goes off again after sleep or a change of screens, because its value then equals the saved original.

The default settings are a starting point, not a measured optimum. [Testing](testing.md) covers how to settle these.
- **Updates.** The installed copy reads `download/latest.json` on the default branch, compares versions, and checks the installer's SHA-256 before running it. It installs only while nothing is changed and no window is open. Whoever can push to this repository can therefore run code on every computer with Travel Mode, so protect the account with two-factor sign-in. Releases are offered by `packaging/publish.py`, only after the Windows tests pass.
- **Radios follow late.** Windows confirms a Wi-Fi or Bluetooth switch before the radio reports its new state. Version 0.6 took that for a refusal and dropped the record of the original, so the radio stayed off. The record now stays, the switch is repeated until Windows reports it, and the tray keeps retrying after Off.
