using CommunityToolkit.Mvvm.ComponentModel;
using DeskInfoSettings.Models;
using DeskInfoSettings.Services;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml.Controls;

namespace DeskInfoSettings.ViewModels;

/// <summary>
/// The settings window's state and actions: which profile is open, the config being edited,
/// status messages, and the debounced live preview. The views only show this and call it;
/// all the work goes through <see cref="IEngine"/> and <see cref="ProfileFiles"/>.
/// </summary>
public sealed partial class MainViewModel : ObservableObject
{
    private const int PreviewDelayMs = 350;

    private readonly IEngine _engine;
    private readonly ProfileFiles _files;
    private readonly DispatcherQueueTimer _previewTimer;
    private string _savedJson = "";
    private int _previewGeneration;

    public MainViewModel(IEngine engine, string? configPath)
    {
        _engine = engine;
        _files = new ProfileFiles(engine);
        Path = configPath ?? _files.DefaultConfigPath();
        _previewTimer = DispatcherQueue.GetForCurrentThread().CreateTimer();
        _previewTimer.Interval = TimeSpan.FromMilliseconds(PreviewDelayMs);
        _previewTimer.IsRepeating = false;
        _previewTimer.Tick += async (_, _) => await RenderPreviewAsync();
    }

    public IEngine Engine => _engine;

    /// <summary>The config being edited. Replaced (not changed) when a file is opened.</summary>
    [ObservableProperty] public partial Config Config { get; set; } = new();

    /// <summary>The file the config came from; a .bgi is saved next to it as .json.</summary>
    [ObservableProperty] public partial string Path { get; set; }

    [ObservableProperty] public partial string StatusTitle { get; set; } = "";
    [ObservableProperty] public partial string StatusMessage { get; set; } = "";
    [ObservableProperty] public partial InfoBarSeverity StatusSeverity { get; set; }
    [ObservableProperty] public partial bool StatusOpen { get; set; }
    [ObservableProperty] public partial bool Busy { get; set; }

    /// <summary>The run-at-logon command DeskInfo registered, or null.</summary>
    [ObservableProperty] public partial string? LogonCommand { get; set; } = Logon.RunCommand();

    public List<string> Fonts { get; private set; } = new();
    public IReadOnlyList<(string Token, string Description)> Tokens { get; private set; } = [];

    /// <summary>Raised with a new preview (PNG bytes), or null and an error message.</summary>
    public event Action<byte[]?, string?>? PreviewUpdated;

    /// <summary>Raised when a new preview starts rendering.</summary>
    public event Action? PreviewStarting;

    /// <summary>Raised after <see cref="Config"/> is replaced, so pages rebuild their controls.</summary>
    public event Action? ConfigReplaced;

    /// <summary>
    /// Set by the content editor: copies what's in the editor into <see cref="Config"/>. Called
    /// before anything reads the lines (preview, save), because the editor keeps its own document.
    /// </summary>
    public Action? CommitContent { get; set; }

    public string SavePath => ProfileFiles.ProfilePath(Path);
    public string? ProfileDir => System.IO.Path.GetDirectoryName(System.IO.Path.GetFullPath(SavePath));
    public string WindowTitle => WindowTitleFor(IsDirty);

    /// <summary>The window title, for when <see cref="IsDirty"/> is already known (it reads the editor).</summary>
    public string WindowTitleFor(bool dirty) => $"DeskInfo Settings — {System.IO.Path.GetFileName(SavePath)}{(dirty ? " •" : "")}";

    public bool IsDirty
    {
        get
        {
            CommitContent?.Invoke();
            return Config.ToJson() != _savedJson;
        }
    }

    /// <summary>Loads the starting profile and the font and field lists.</summary>
    public async Task StartAsync()
    {
        await OpenAsync(Path);
        try
        {
            Fonts = [.. await _engine.FontsAsync()];
            Tokens = await _engine.TokensAsync();
        }
        catch (EngineException e)
        {
            SetStatus("DeskInfo.exe isn't available", e.Message, InfoBarSeverity.Error);
        }
        ConfigReplaced?.Invoke();
    }

    public async Task OpenAsync(string path)
    {
        Busy = true;
        try
        {
            var opened = await _files.OpenAsync(path);
            Path = path;
            Config = opened.Config;
            // An imported .bgi hasn't been saved as a profile yet, so it counts as changed.
            _savedJson = opened.Imported ? "" : Config.ToJson();
            if (opened.Message is not null)
                SetStatus(opened.Imported ? "BgInfo file imported" : "Problem reading the profile", opened.Message,
                    opened.Imported ? InfoBarSeverity.Informational : InfoBarSeverity.Warning);
            else
                StatusOpen = false;
            Log.Info($"Opened {path}");
            ConfigReplaced?.Invoke();
            Changed();
        }
        finally
        {
            Busy = false;
        }
    }

    /// <summary>Call after any edit: refreshes the title and schedules a new preview.</summary>
    public void Changed()
    {
        OnPropertyChanged(nameof(WindowTitle));
        _previewTimer.Stop();
        _previewTimer.Start();
    }

    /// <summary>Saves to <paramref name="path"/> (default: the current profile). False if it failed.</summary>
    public async Task<bool> SaveAsync(string? path = null)
    {
        CommitContent?.Invoke();
        string target = path ?? SavePath;
        try
        {
            string before = Config.ToJson();
            var problems = await _files.SaveAsync(Config, target);
            Path = target;
            _savedJson = Config.ToJson();
            // Pictures copied next to the profile get new paths: the pages show those.
            if (_savedJson != before) ConfigReplaced?.Invoke();
            OnPropertyChanged(nameof(WindowTitle));
            if (problems.Count > 0)
                SetStatus("Saved, with problems", string.Join("\n", problems), InfoBarSeverity.Warning);
            else
                SetStatus("Saved", target, InfoBarSeverity.Success);
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            Log.Error($"Couldn't save {target}", e);
            SetStatus("Couldn't save", e.Message, InfoBarSeverity.Error);
            return false;
        }
    }

    /// <summary>Saves, then draws the desktop now.</summary>
    public async Task ApplyAsync()
    {
        if (await SaveAsync())
            await RunAsync(["/timer:0"], "Applied", "The desktop has been redrawn.");
    }

    public Task RestoreAsync() =>
        RunAsync(["--restore"], "Wallpaper restored", "Your original wallpaper is back. DeskInfo stays installed.");

    /// <summary>Turns run-at-logon on (optionally watching for changes) or off.</summary>
    public async Task SetLogonAsync(bool on, bool watch)
    {
        if (on && IsDirty && !await SaveAsync()) return;
        string[] args = on ? (watch ? ["--install", "--watch"] : ["--install"]) : ["--uninstall"];
        await RunAsync(args, on ? "Starts at logon" : "Removed from logon",
            on ? "DeskInfo will draw the info each time you sign in." : "DeskInfo won't start at logon, and your wallpaper is back.");
        LogonCommand = Logon.RunCommand();
    }

    private async Task RunAsync(string[] args, string title, string message)
    {
        Busy = true;
        try
        {
            string output = await _engine.RunAsync(args, SavePath);
            SetStatus(title, output.Length > 0 ? output : message, InfoBarSeverity.Success);
        }
        catch (EngineException e)
        {
            SetStatus("DeskInfo reported a problem", e.Message, InfoBarSeverity.Error);
        }
        finally
        {
            Busy = false;
        }
    }

    public void SetStatus(string title, string message, InfoBarSeverity severity)
    {
        StatusTitle = title;
        StatusMessage = message;
        StatusSeverity = severity;
        StatusOpen = true;
        int shown = ++_statusGeneration;
        // Good news goes away by itself; warnings and errors stay until closed.
        if (severity == InfoBarSeverity.Success)
        {
            var timer = DispatcherQueue.GetForCurrentThread().CreateTimer();
            timer.Interval = TimeSpan.FromSeconds(4);
            timer.IsRepeating = false;
            timer.Tick += (_, _) => { if (shown == _statusGeneration) StatusOpen = false; };
            timer.Start();
        }
    }

    private int _statusGeneration;

    private async Task RenderPreviewAsync()
    {
        CommitContent?.Invoke();
        int generation = ++_previewGeneration;
        PreviewStarting?.Invoke();
        try
        {
            var json = ProfileFiles.ForPreview(Config, ProfileDir).ToJson();
            var png = await _engine.PreviewAsync(json);
            // Only the newest request is shown: an older one finishing late is dropped.
            if (generation == _previewGeneration) PreviewUpdated?.Invoke(png, null);
        }
        catch (Exception e) when (e is EngineException or IOException)
        {
            if (generation == _previewGeneration) PreviewUpdated?.Invoke(null, e.Message);
        }
    }
}
