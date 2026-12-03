using System;
using System.IO;
using System.Linq;
using System.Net.NetworkInformation;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.Win32;

namespace DeskInfo
{
    internal static class Program
    {
        private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        private const string RunValue = "DeskInfo";
        private const string QuitEventName = @"Local\DeskInfo.Quit";
        private const string WatchMutexName = @"Local\DeskInfo.Watch";

        private const string Help = @"DeskInfo - system information on your wallpaper, done right for multi-monitor.

Usage: DeskInfo.exe [command] [--config <file>]

  (no command)        Render once and exit (like BgInfo).
  --watch             Stay resident (~0% CPU, sleeps on window messages) and redraw
                      when monitors are docked/undocked, resolution/DPI changes,
                      the network/IP changes, the session is unlocked or resumed,
                      or you pick a new wallpaper in Settings.
  --install [--watch] Start automatically at logon (HKCU Run key), then render now.
  --uninstall         Remove from logon, stop the watcher and restore your wallpaper.
  --restore           Put your original wallpaper back (keeps DeskInfo installed).
  --stop              Stop a running --watch instance.
  --recapture         Treat the current wallpaper as the new original, then render.
  --preview <folder>  Write the per-monitor images to a folder; don't change the desktop.
  --edit              Open the config file in Notepad (created with defaults if missing).
  --tokens            List the available {Tokens}.
  --config <file>     Use a specific config file. Default: config.json next to the exe
                      if present, otherwise %APPDATA%\DeskInfo\config.json.

Log: %LOCALAPPDATA%\DeskInfo\deskinfo.log";

        [STAThread]
        private static int Main(string[] args)
        {
            Native.EnsurePerMonitorDpiAware();
            var a = args.Select(x => x.Trim()).ToList();
            bool Has(string flag) => a.Any(x => string.Equals(x, flag, StringComparison.OrdinalIgnoreCase) || string.Equals(x, "/" + flag.TrimStart('-'), StringComparison.OrdinalIgnoreCase));
            string Value(string flag)
            {
                int i = a.FindIndex(x => string.Equals(x, flag, StringComparison.OrdinalIgnoreCase));
                return i >= 0 && i + 1 < a.Count ? a[i + 1] : null;
            }

            try
            {
                if (Has("--help") || Has("-h") || Has("/?")) { Console(Help); return 0; }
                if (Has("--tokens"))
                {
                    Console("Built-in tokens:\n  {" + string.Join("}\n  {", SystemInfo.TokenNames) + "}\n\n" +
                            "Dynamic tokens:\n  {env:VARIABLE}\n  {reg:HKLM\\Path\\To\\Key\\ValueName}\n  {wmi:Win32_Class.Property}");
                    return 0;
                }

                string cfgPath = Value("--config") ?? Config.DefaultPath();
                cfgPath = Path.GetFullPath(Environment.ExpandEnvironmentVariables(cfgPath));

                if (Has("--edit"))
                {
                    Config.Load(cfgPath, createIfMissing: true);
                    System.Diagnostics.Process.Start("notepad.exe", "\"" + cfgPath + "\"");
                    return 0;
                }
                if (Has("--stop")) { SignalQuit(); return 0; }
                if (Has("--restore")) { SignalQuit(); Engine.Restore(); return 0; }
                if (Has("--uninstall"))
                {
                    using (var k = Registry.CurrentUser.OpenSubKey(RunKey, true)) k?.DeleteValue(RunValue, false);
                    SignalQuit();
                    Thread.Sleep(500);
                    Engine.Restore();
                    Console("DeskInfo removed from startup and your wallpaper was restored.");
                    return 0;
                }

                var cfg = Config.Load(cfgPath, createIfMissing: true);

                if (Value("--preview") is string previewDir)
                {
                    previewDir = Path.GetFullPath(previewDir);
                    Engine.Apply(cfg, previewDir);
                    Console("Preview images written to " + previewDir);
                    return 0;
                }

                if (Has("--install"))
                {
                    string exe = typeof(Program).Assembly.Location;
                    string cmd = $"\"{exe}\"" + (Has("--watch") ? " --watch" : "") + (Value("--config") != null ? $" --config \"{cfgPath}\"" : "");
                    using (var k = Registry.CurrentUser.CreateSubKey(RunKey)) k.SetValue(RunValue, cmd);
                    Console("Installed: DeskInfo will run at logon:\n  " + cmd);
                    if (Has("--watch"))
                    {
                        // Start the watcher now in its own process so this command returns.
                        System.Diagnostics.Process.Start(exe, cmd.Substring(exe.Length + 2).Trim());
                        return 0;
                    }
                }

                if (Has("--watch")) return Watch(cfgPath);

                Engine.Apply(cfg, recapture: Has("--recapture"));
                return 0;
            }
            catch (Exception ex)
            {
                Log.Write("Fatal: " + ex);
                Console("Error: " + ex.Message + "\nSee " + Paths.Log);
                return 1;
            }
        }

        // --------------------------------------------------------------------------- watch mode

        [Flags]
        private enum Reason { None = 0, Display = 1, Network = 2, Session = 4, Wallpaper = 8, Timer = 16, Config = 32 }

        private static readonly object Gate = new object();
        private static Reason _pending;
        private static readonly AutoResetEvent Trigger = new AutoResetEvent(false);

        private static void Raise(Reason r)
        {
            lock (Gate) _pending |= r;
            Trigger.Set();
        }

        private static int Watch(string cfgPath)
        {
            using (var mutex = new Mutex(true, WatchMutexName, out bool first))
            {
                if (!first) { Log.Write("Watcher already running; exiting."); return 0; }
                using (var quit = new EventWaitHandle(false, EventResetMode.ManualReset, QuitEventName))
                {
                    quit.Reset();
                    Log.Write("Watcher started.");

                    // SystemEvents only fires if its hidden window has a message pump. Subscribing from an
                    // MTA thread makes it create its own dedicated thread for that, so our STA main thread
                    // (which owns the COM wallpaper object) can simply block.
                    Task.Run(() =>
                    {
                        SystemEvents.DisplaySettingsChanged += (s, e) => Raise(Reason.Display);
                        SystemEvents.UserPreferenceChanged += (s, e) =>
                        {
                            if (e.Category == UserPreferenceCategory.Desktop) Raise(Reason.Wallpaper);
                        };
                        SystemEvents.SessionSwitch += (s, e) =>
                        {
                            if (e.Reason == SessionSwitchReason.SessionUnlock || e.Reason == SessionSwitchReason.ConsoleConnect ||
                                e.Reason == SessionSwitchReason.RemoteConnect) Raise(Reason.Session);
                        };
                        SystemEvents.PowerModeChanged += (s, e) => { if (e.Mode == PowerModes.Resume) Raise(Reason.Session); };
                    }).Wait();
                    NetworkChange.NetworkAddressChanged += (s, e) => Raise(Reason.Network);

                    // Redraw when the config file is saved.
                    FileSystemWatcher fsw = null;
                    try
                    {
                        fsw = new FileSystemWatcher(Path.GetDirectoryName(cfgPath), Path.GetFileName(cfgPath))
                        { NotifyFilter = NotifyFilters.LastWrite | NotifyFilters.Size | NotifyFilters.FileName };
                        fsw.Changed += (s, e) => Raise(Reason.Config);
                        fsw.Created += (s, e) => Raise(Reason.Config);
                        fsw.Renamed += (s, e) => Raise(Reason.Config);
                        fsw.EnableRaisingEvents = true;
                    }
                    catch (Exception ex) { Log.Write("Config watcher unavailable: " + ex.Message); }

                    RenderSafe(cfgPath, Reason.None);

                    var handles = new WaitHandle[] { quit, Trigger };
                    while (true)
                    {
                        var cfg = SafeLoad(cfgPath);
                        int timeout = cfg.RefreshMinutes > 0 ? cfg.RefreshMinutes * 60_000 : Timeout.Infinite;
                        int which = WaitHandle.WaitAny(handles, timeout);
                        if (which == 0) break;
                        if (which == WaitHandle.WaitTimeout) Raise(Reason.Timer);

                        // Debounce: docking fires a burst of display + network events over a few seconds.
                        // Wait until things have been quiet for 2 s before redrawing.
                        while (Trigger.WaitOne(2000)) { if (quit.WaitOne(0)) break; }
                        if (quit.WaitOne(0)) break;

                        Reason r;
                        lock (Gate) { r = _pending; _pending = Reason.None; }
                        RenderSafe(cfgPath, r);
                    }

                    fsw?.Dispose();
                    Log.Write("Watcher stopped.");
                }
            }
            return 0;
        }

        private static void RenderSafe(string cfgPath, Reason reason)
        {
            try
            {
                // Setting the wallpaper ourselves also raises a Desktop preference change. Only treat a
                // wallpaper-change event as meaningful if a monitor now shows something we didn't put
                // there – otherwise we'd redraw in an endless loop.
                if (reason == Reason.Wallpaper && !Engine.HasForeignWallpaper()) return;
                Log.Write("Redraw: " + (reason == Reason.None ? "startup" : reason.ToString()));
                Engine.Apply(SafeLoad(cfgPath));
            }
            catch (Exception ex) { Log.Write("Render failed: " + ex); }
        }

        private static Config SafeLoad(string path)
        {
            // The file may be mid-save in an editor; retry briefly, then fall back to defaults.
            for (int i = 0; i < 5; i++)
            {
                try { return Config.Load(path, createIfMissing: false); }
                catch (IOException) { Thread.Sleep(200); }
                catch (Exception ex) { Log.Write("Config error (using defaults): " + ex.Message); break; }
            }
            return new Config();
        }

        private static void SignalQuit()
        {
            try
            {
                if (EventWaitHandle.TryOpenExisting(QuitEventName, out var ev))
                    using (ev) ev.Set();
            }
            catch { }
        }

        private static void Console(string text)
        {
            // We're a GUI-subsystem exe (no console window flashes at logon), so borrow the parent's console.
            if (Native.AttachConsole(Native.ATTACH_PARENT_PROCESS))
            {
                var o = new StreamWriter(System.Console.OpenStandardOutput()) { AutoFlush = true };
                o.WriteLine();
                o.WriteLine(text);
            }
            Log.Write(text.Split('\n')[0]);
        }
    }
}
