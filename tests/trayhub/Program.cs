// Runs docs/trayhub/TravelModeClient.cs against the installed Travel Mode. This changes power settings: use a
// disposable virtual machine only.
using System.Diagnostics;
using TrayHub.Shell;

int failed = 0;
void Check(string what, bool ok, object? detail = null)
{
    Console.WriteLine($"{(ok ? "PASS" : "FAIL")} {what} {detail}");
    failed += ok ? 0 : 1;
}

// Display off, plugged in and on battery, from Windows itself and not from Travel Mode's own records.
static string Windows()
{
    using Process p = Process.Start(new ProcessStartInfo("powercfg", "/query SCHEME_CURRENT SUB_VIDEO VIDEOIDLE") { RedirectStandardOutput = true })!;
    string[] lines = p.StandardOutput.ReadToEnd().Split('\n');
    return string.Join(" ", lines.Where(l => l.Contains("Current")).Select(l => Convert.ToInt32(l.Trim().Split(' ')[^1], 16)));
}

static int Copies() => Process.GetProcessesByName("travelmode").Length;
TimeSpan limit = TimeSpan.FromSeconds(40);

if (args is ["absent"])
{
    Check("without Travel Mode it says so", TravelModeClient.Read() == PowerSaving.NotInstalled);
    Check("and switching does nothing", await TravelModeClient.SetAsync(true, limit) == PowerSaving.NotInstalled);
    return failed;
}

foreach (Process p in Process.GetProcessesByName("travelmode"))
{
    p.Kill();
    p.WaitForExit();
}

string before = Windows();
if (args is ["held", string how])
{
    // What happens to a change while another program has the file open?
    await TravelModeClient.SetAsync(true, limit);
    await TravelModeClient.SetAsync(false, limit);
    FileShare share = how == "shared" ? FileShare.ReadWrite | FileShare.Delete : FileShare.Read;
    PowerSaving held;
    using (new FileStream(Path.Combine(TravelModeClient.DataFolder, "state.json"), FileMode.Open, FileAccess.Read, share))
    {
        held = await TravelModeClient.SetAsync(true, TimeSpan.FromSeconds(6));
    }

    bool changed = Windows() != before;
    Check($"file held open, {how}: {(share == FileShare.Read ? "the change is refused" : "the change goes through")}", changed == (how == "shared"), $"{held}, display off after: {Windows()}");
    return failed;
}

Check("it starts off", TravelModeClient.Read() == PowerSaving.Off, $"display off after: {before}");

// Read as fast as possible throughout, to show that reading never gets in the way of saving.
using CancellationTokenSource stop = new();
HashSet<PowerSaving> seen = [];
int reads = 0, misses = 0;
Task reader = Task.Run(() =>
{
    while (!stop.IsCancellationRequested)
    {
        try
        {
            seen.Add(TravelModeClient.Read());
            reads++;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Text.Json.JsonException)
        {
            misses++;
        }
    }
});

for (int round = 1; round <= 5; round++)
{
    Stopwatch time = Stopwatch.StartNew();
    PowerSaving on = await TravelModeClient.SetAsync(true, limit);
    string during = Windows();
    Check($"round {round}: on{(round == 1 ? ", starting the tray first" : "")}", on == PowerSaving.On && during == "60 60", $"{on}, display off after: {during}, {time.Elapsed.TotalSeconds:0.0} s");
    time.Restart();
    PowerSaving off = await TravelModeClient.SetAsync(false, limit);
    string after = Windows();
    Check($"round {round}: off", off == PowerSaving.Off && after == before, $"{off}, display off after: {after}, {time.Elapsed.TotalSeconds:0.0} s");
}

stop.Cancel();
await reader;
Check("reading never blocked it", reads > 100, $"{reads} reads, {misses} to try again, seen: {string.Join(", ", seen)}");
Check("asking for off twice is harmless", await TravelModeClient.SetAsync(false, limit) == PowerSaving.Off);

// A second one is its helper, which watches the apps for ten seconds.
for (int i = 0; i < 40 && Copies() > 1; i++)
{
    await Task.Delay(500);
}

Check("one tray only", Copies() == 1, Copies());
Check("no watts without a battery", TravelModeClient.AverageWatts() is null);
TravelModeClient.OpenWindow();
await Task.Delay(4000);
Check("its window opens", Process.GetProcessesByName("travelmode-settings").Length == 1);
return failed;
