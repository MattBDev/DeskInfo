using DeskInfoSettings.Services;
using DeskInfoSettings.ViewModels;
using DeskInfoSettings.Views;
using Microsoft.UI.Xaml;

namespace DeskInfoSettings;

/// <summary>
/// Opens the settings window (<c>DeskInfo.exe --settings</c>) or the "current values" window
/// that the tray menu and <c>DeskInfo.exe --info</c> open. <see cref="Program"/> says which, and
/// which profile (<c>--config &lt;file&gt;</c>, or the default one when null).
/// </summary>
public partial class App : Application
{
    private readonly UiWindow _which;
    private readonly string? _config;
    private readonly int _countdown;
    private Window? _window;

    public App(UiWindow which, string? config, int countdown)
    {
        _which = which;
        _config = config;
        _countdown = countdown;
        InitializeComponent();
        UnhandledException += (_, e) => Log.Error("Unhandled error in the settings window", e.Exception);
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        var engine = new EngineClient();
        _window = _which == UiWindow.Info
            ? new InfoWindow(engine, _config ?? new ProfileFiles(engine).DefaultConfigPath())
            : new MainWindow(new MainViewModel(engine, _config), _countdown);
        _window.Activate();
    }
}
