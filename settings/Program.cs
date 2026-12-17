using System.Runtime.InteropServices;
using DeskInfoSettings.Services;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;

namespace DeskInfoSettings;

/// <summary>Which window to open. The numbers are shared with <c>engine/src/ui.rs</c>.</summary>
public enum UiWindow
{
    Settings = 0,
    Info = 1,
}

/// <summary>
/// How the windows start. DeskInfo is one program, like BgInfo: <c>DeskInfo.exe --settings</c> and
/// <c>--info</c> open these windows. DeskInfo.exe is the Rust engine; this C# code is compiled
/// (Native AOT) to <c>DeskInfo.dll</c>, which the exe loads only when a window opens
/// (<c>engine/src/ui.rs</c>) and enters through <see cref="UiMain"/>. The .NET runtime starts on
/// that first call, so the watcher and the redraw processes never pay for it.
///
/// XAML's generated <c>Main</c> is turned off (<c>DISABLE_XAML_GENERATED_MAIN</c>) because the
/// window, the config file and the error handling come from the exe, not the command line.
/// </summary>
public static class Program
{
    /// <summary>
    /// True when DeskInfo.exe loaded this code and called <see cref="UiMain"/>: the exe is then
    /// also the engine (<see cref="EngineClient"/> runs it for previews and fonts). False in a
    /// Debug build started on its own, whose exe has only the windows. Don't use
    /// <c>RuntimeFeature.IsDynamicCodeSupported</c> for this: projects with <c>PublishAot</c>
    /// report false in Debug builds too, and the window would then run itself as the engine,
    /// opening a new window for every preview.
    /// </summary>
    internal static bool HostedByEngine { get; private set; }

    /// <summary>
    /// Set by <see cref="MainWindow"/> when BgInfo's countdown ran out with nobody touching the
    /// window. <see cref="UiMain"/> then returns 3, and DeskInfo.exe draws the desktop and exits.
    /// </summary>
    internal static bool CountdownRanOut { get; set; }

    /// <summary>What <see cref="UiMain"/> returns when <see cref="CountdownRanOut"/>; see <c>engine/src/ui.rs</c>.</summary>
    private const int DrawNow = 3;

    /// <summary>
    /// Called by DeskInfo.exe (<c>engine/src/ui.rs</c>) on its main thread, which it has
    /// already set up for COM's single-threaded apartment, as WinUI needs. <paramref name="countdown"/>
    /// is BgInfo's countdown in seconds (0 for none): <c>DeskInfo.exe</c> with no command passes
    /// 10. Returns 0 when the user closed the window, 3 when the countdown ran out (DeskInfo.exe
    /// then draws), anything else when it couldn't open; the reason is in the log. Exceptions must
    /// not escape: there is no .NET code above us to catch them.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "deskinfo_ui_main")]
    private static unsafe int UiMain(int window, char* config, int countdown)
    {
        try
        {
            HostedByEngine = true;
            string? path = config is null ? null : new string(config);
            return Run((UiWindow)window, string.IsNullOrEmpty(path) ? null : path, countdown);
        }
        catch (Exception e)
        {
            Log.Error("The window couldn't open", e);
            return 1;
        }
    }

    /// <summary>
    /// The entry point of a Debug build (<c>dotnet run</c>, F5 in Visual Studio): a normal .NET
    /// program with only the windows, which runs the engine from <c>engine\target</c>. Takes the
    /// same arguments as DeskInfo.exe: <c>--info</c>, <c>--config &lt;file&gt;</c> and, to try
    /// BgInfo's countdown, <c>/timer:N</c>. With no arguments it opens the settings window
    /// without a countdown, and when a countdown runs out it only closes (exit code 3): drawing
    /// on your desktop from a dev build is left to DeskInfo.exe. The published DeskInfo.dll never
    /// runs this.
    /// </summary>
    [STAThread]
    private static int Main(string[] args)
    {
        var window = UiWindow.Settings;
        string? config = null;
        int countdown = 0;
        for (int i = 0; i < args.Length; i++)
        {
            string arg = args[i].ToLowerInvariant();
            if (arg.StartsWith("/timer:") || arg.StartsWith("--timer:"))
            {
                countdown = int.TryParse(arg[(arg.IndexOf(':') + 1)..], out int s) ? s : 10;
                continue;
            }
            switch (arg)
            {
                case "--settings": window = UiWindow.Settings; break;
                case "--info": window = UiWindow.Info; break;
                case "--config" when i + 1 < args.Length: config = Path.GetFullPath(args[++i]); break;
                default:
                    // Anything else is an engine command (--preview, --fonts…), which this exe
                    // can't run: refuse rather than open a window that might start more of them.
                    Log.Error($"This Debug build only opens the windows; it can't run '{args[i]}'. Build the engine with cargo build.");
                    return 2;
            }
        }
        return Run(window, config, countdown);
    }

    /// <summary>What XAML's generated <c>Main</c> does, with our window, config and countdown passed to <see cref="App"/>.</summary>
    private static int Run(UiWindow window, string? config, int countdown)
    {
        XamlCheckProcessRequirements();
        WinRT.ComWrappersSupport.InitializeComWrappers();
        Application.Start(_p =>
        {
            var context = new DispatcherQueueSynchronizationContext(DispatcherQueue.GetForCurrentThread());
            SynchronizationContext.SetSynchronizationContext(context);
            _ = new App(window, config, countdown);
        });
        return CountdownRanOut ? DrawNow : 0;
    }

    [DllImport("Microsoft.ui.xaml.dll")]
    private static extern void XamlCheckProcessRequirements();
}
