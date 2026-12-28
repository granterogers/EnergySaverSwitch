# Getting your original settings back

Try these in order. Each is safe to repeat.

1. Right-click the tray icon and choose **Restore original settings**.
2. If the icon is missing, start Travel Mode again. It picks up where it left off.
3. Open the folder with `travelmode.exe`, type `cmd` in the address bar, press Enter and run:

   ```
   travelmode.exe --restore
   ```

   In PowerShell, type `.\travelmode.exe --restore | Out-Host` instead.

   It lists each setting and says so plainly if one could not be restored.

The originals are kept in `%LOCALAPPDATA%\TravelMode\data\state.json`, or in the `data` folder of the portable version. Each entry under `journal` has an `original` value. Do not delete this file while a Travel profile is active.

**A setting stays unresolved** when its device is missing or a policy blocks it. Reconnect the display or adapter, or open the lid, and Travel Mode tries again.

**If the file is lost**, set these by hand in Windows Settings: power mode, screen and sleep timeouts and Energy Saver under System > Power, brightness and refresh rate under System > Display. As a last resort, `powercfg -restoredefaultschemes` resets all power plans to Windows defaults. It also discards any plan settings from you or your organisation.
