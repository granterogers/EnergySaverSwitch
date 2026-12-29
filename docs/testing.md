# Testing on a real laptop

Get approval first if the computer is managed by an organisation.

## 1. First run

The quick way is `tests/check.ps1`: it switches saving on and off once, checks that every setting comes back, takes a rough power reading and copies a report. By hand, about 15 minutes:

1. In PowerShell, in the program folder, run `.\travelmode.exe --status | Out-Host` and keep the output. It changes nothing.
2. Record a baseline: `powercfg /query SCHEME_CURRENT > before.txt`. Note brightness and power mode.
3. Start Travel Mode, switch Power Saving on, then run `--status` again and check each item.
4. Choose Normal. `powercfg /query SCHEME_CURRENT > after.txt` must match `before.txt`, and brightness and power mode must be back.
5. Repeat after ending `travelmode.exe` in Task Manager and starting it again.
6. Repeat once docked, once with the lid closed and once across a restart.
7. If Dell Optimizer or similar is installed, wait ten minutes with Power Saving on and check whether it changes the power mode back.

## 2. Does it save energy?

The quick way is `tests/battery-test.ps1`. Pasted into PowerShell on an unplugged laptop, it alternates Normal and Power Saving for about an hour with the screen on and the same small task running, then prints the difference and its margin.

To compare other tools too, set `"record_csv": true` in `%LOCALAPPDATA%\TravelMode\data\config.json` and restart it. Compare, one at a time:

1. Normal settings
2. Windows Energy Saver alone
3. Best power efficiency alone
4. The manufacturer's battery mode alone
5. Travel Mode Power Saving

For each: unplug, start between 80% and 90%, wait five minutes, then run the same workload for at least 20 minutes. Do every case three times in mixed order. Keep brightness, Wi-Fi network, room temperature, open apps and external displays the same, except where the setting itself is under test.

Report the mean and the spread of `battery_rate_mw`. A difference smaller than the spread is not a saving.

For tasks with an end, such as a build or a local AI job, compare **energy per task**: average watts × hours. 30 W for 10 minutes is 5 Wh. 18 W for 20 minutes is 6 Wh, so the lower wattage loses.

## 3. Decide

Travel Mode is worth its place if it beats the best of cases 2 to 4 by more than the spread. Drop any setting that does not help on its own. Combined savings rarely add up.

For standby, compare `powercfg /sleepstudy` for two nights with and without the hibernate timeout.
