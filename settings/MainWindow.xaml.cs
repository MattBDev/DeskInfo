using System.ComponentModel;
using System.Runtime.InteropServices;
using DeskInfoSettings.Services;
using DeskInfoSettings.ViewModels;
using DeskInfoSettings.Views;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;
using Windows.Storage.Streams;

namespace DeskInfoSettings;

/// <summary>
/// The settings window: navigation on the left, the page in the middle and a live preview of the
/// desktop beside it (or above it when the window is narrow).
/// </summary>
public sealed partial class MainWindow : Window
{
    /// <summary>Below this width (DIPs) the preview moves above the page.</summary>
    private const double NarrowWidth = 1080;

    private readonly ContentView _content;
    private string _page = "content";
    private bool _closeConfirmed;
    /// <summary>The user's own show/hide choice for the preview; null until they make one.</summary>
    private bool? _previewChoice;
    /// <summary>Seconds left of BgInfo's countdown; 0 when there's none (or it was stopped).</summary>
    private int _countdown;
    /// <summary>Ticks once a second while the countdown runs. A field, so it isn't collected.</summary>
    private DispatcherQueueTimer? _countdownTimer;

    public MainViewModel Vm { get; }

    /// <summary>The title bar's second line: the profile's file name and whether it has unsaved changes.</summary>
    public string Subtitle { get; private set; }

    /// <param name="vm">The profile to open.</param>
    /// <param name="countdown">BgInfo's countdown in seconds, or 0 for none (see <see cref="StartCountdown"/>).</param>
    public MainWindow(MainViewModel vm, int countdown = 0)
    {
        _countdown = Math.Max(0, countdown);
        Vm = vm;
        Subtitle = System.IO.Path.GetFileName(vm.SavePath);
        InitializeComponent();
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(AppTitleBar);
        AppWindow.SetIcon("Assets/AppIcon.ico");
        Dialogs.Owner = AppWindow.Id;
        Activated += OnFirstActivated;
        // TitleBar puts its own Title on the window when it loads, after the profile has usually
        // been opened: put the file name back.
        AppTitleBar.Loaded += (_, _) => UpdateTitle();

        _content = new ContentView(vm);
        vm.PropertyChanged += OnVmChanged;
        vm.PreviewUpdated += OnPreview;
        vm.PreviewStarting += () => PreviewBusy.IsActive = true;
        vm.ConfigReplaced += () => { if (_page != "content") ShowPage(_page); };
        Root.SizeChanged += (_, e) => Arrange(e.NewSize.Width, e.NewSize.Height);
        AppWindow.Closing += OnClosing;

        Nav.SelectedItem = Nav.MenuItems[0];
        StartAsync().Forget("Starting", e => Vm.SetStatus("Couldn't start", e.Message, InfoBarSeverity.Error));
    }

    private async Task StartAsync()
    {
        await Vm.StartAsync();
#if DEBUG
        if (Environment.GetEnvironmentVariable("DESKINFO_SELFTEST") == "1")
        {
            bool ok = await _content.SelfTestAsync(Environment.GetEnvironmentVariable("DESKINFO_SELFTEST_PICTURE"));
            await Vm.SaveAsync();
            Log.Info($"SELFTEST DONE {(ok ? "PASS" : "FAIL")}");
        }
#endif
    }

    public static Visibility ShowIf(bool on) => on ? Visibility.Visible : Visibility.Collapsed;

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr hwnd);

    /// <summary>
    /// 1280×860 DIPs: navigation (220) + a 1000-wide page area + the 420 preview would be more than
    /// most laptops have, so the page shrinks; the narrow layout takes over below 1080.
    /// </summary>
    private void OnFirstActivated(object sender, WindowActivatedEventArgs e)
    {
        Activated -= OnFirstActivated;
        SizeToScreen();
        StartCountdown();
    }

    // ------------------------------------------------------------ BgInfo's countdown

    /// <summary>
    /// What <c>Bginfo.exe</c> does when it's started without <c>/timer:0</c>: show the window,
    /// and if nobody touches it for N seconds (10 by default), draw and exit. Any click or key
    /// press in the window stops it for good, as selecting anything in BgInfo's dialog does; the
    /// user then draws with <b>Save and apply</b>. The drawing itself is DeskInfo.exe's job:
    /// the window only closes and says so (<see cref="Program.CountdownRanOut"/>), so the
    /// engine's code never loads into this process. Counting starts when the window is shown,
    /// not when the process starts (the first start after an install can take a while).
    /// </summary>
    private void StartCountdown()
    {
        if (_countdown <= 0) return;
        ShowCountdown();
        CountdownBar.IsOpen = true;
        // handledEventsToo: buttons and text boxes handle their own clicks and keys, and those
        // must stop the countdown too.
        Root.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) => StopCountdown("a click")), true);
        Root.AddHandler(UIElement.KeyDownEvent, new KeyEventHandler((_, _) => StopCountdown("a key press")), true);
        _countdownTimer = DispatcherQueue.CreateTimer();
        _countdownTimer.Interval = TimeSpan.FromSeconds(1);
        _countdownTimer.Tick += (_, _) => OnCountdownTick();
        _countdownTimer.Start();
        Log.Info($"Countdown started: {_countdown} s");
    }

    private void ShowCountdown() =>
        CountdownBar.Title = $"Drawing on the desktop in {_countdown} second{(_countdown == 1 ? "" : "s")}";

    private void OnCountdownTick()
    {
        if (--_countdown > 0)
        {
            ShowCountdown();
            return;
        }
        _countdownTimer?.Stop();
        Log.Info("Countdown ran out: closing so DeskInfo.exe draws");
        Program.CountdownRanOut = true;
        _closeConfirmed = true; // nothing was edited (any edit stops the countdown)
        Close();
    }

    private void StopCountdown(string why)
    {
        if (_countdownTimer is null || _countdown <= 0) return;
        _countdownTimer.Stop();
        _countdown = 0;
        CountdownBar.IsOpen = false;
        Log.Info($"Countdown stopped by {why}");
    }

    private void SizeToScreen()
    {
        // Open on the primary display: that's the monitor the preview shows. Move there first so
        // the window takes that display's DPI, then size it in its pixels.
        var area = DisplayArea.Primary.WorkArea;
        AppWindow.Move(new PointInt32(area.X + 40, area.Y + 40));
        var hwnd = WinRT.Interop.WindowNative.GetWindowHandle(this);
        double scale = GetDpiForWindow(hwnd) / 96.0;
        int width = (int)Math.Min(1280 * scale, area.Width * 0.92);
        int height = (int)Math.Min(860 * scale, area.Height * 0.92);
        AppWindow.MoveAndResize(new RectInt32(area.X + (area.Width - width) / 2, area.Y + (area.Height - height) / 2, width, height));
        Log.Info($"Window {width}x{height} px at scale {scale} (work area {area.Width}x{area.Height})");
        if (AppWindow.Presenter is OverlappedPresenter p)
        {
            p.PreferredMinimumWidth = (int)Math.Min(560 * scale, area.Width);
            p.PreferredMinimumHeight = (int)Math.Min(420 * scale, area.Height);
        }
    }

    private void Arrange(double width, double height)
    {
        bool narrow = width < NarrowWidth;
        // Narrow: the preview sits above the page and may take at most a quarter of the height,
        // so the page always has room. Wide: it's a column beside the page.
        Grid.SetRow(PreviewPane, 0);
        Grid.SetColumn(PreviewPane, narrow ? 0 : 1);
        Grid.SetRowSpan(PreviewPane, narrow ? 1 : 2);
        PreviewPane.Width = narrow ? double.NaN : width >= 1400 ? 460 : 380;
        PreviewPane.Margin = narrow ? new Thickness(0, 0, 8, 0) : new Thickness(0, 0, 0, 24);
        PreviewPane.Padding = narrow ? new Thickness(12, 8, 12, 10) : new Thickness(16);
        PreviewImage.MaxHeight = narrow ? Math.Clamp(height * 0.25, 70, 220) : double.PositiveInfinity;
        PreviewCaption.Visibility = ShowIf(!narrow);
        // A short window has no room for both: the preview starts hidden there (the toggle shows it).
        bool show = _previewChoice ?? height >= 560;
        PreviewPane.Visibility = ShowIf(show);
        PreviewToggle.IsChecked = show;
        Header.Padding = height < 640 ? new Thickness(24, 4, 12, 0) : new Thickness(32, 12, 16, 4);
        PageTitle.Style = (Style)Application.Current.Resources[height < 640 ? "SubtitleTextBlockStyle" : "TitleTextBlockStyle"];
    }

    private void OnTogglePreview(object sender, RoutedEventArgs e)
    {
        _previewChoice = PreviewToggle.IsChecked == true;
        PreviewPane.Visibility = ShowIf(_previewChoice.Value);
    }
    private void OnVmChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName is nameof(MainViewModel.WindowTitle) or nameof(MainViewModel.Path)) UpdateTitle();
    }

    /// <summary>The window title and the title bar's subtitle: the profile's file name and whether it has unsaved changes.</summary>
    private void UpdateTitle()
    {
        // IsDirty reads the whole editor back into the config, so it's asked once for both.
        bool dirty = Vm.IsDirty;
        Title = Vm.WindowTitleFor(dirty);
        Subtitle = System.IO.Path.GetFileName(Vm.SavePath) + (dirty ? "  •  unsaved changes" : "");
        Bindings.Update();
    }

    // ------------------------------------------------------------ pages

    private void OnNavigate(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.SelectedItem is NavigationViewItem { Tag: string tag }) ShowPage(tag);
    }

    private void ShowPage(string tag)
    {
        if (_page == "content" && tag != "content") Vm.CommitContent?.Invoke();
        _page = tag;
        PageTitle.Text = tag switch
        {
            "appearance" => "Appearance",
            "layout" => "Layout",
            "background" => "Background",
            "behavior" => "Behavior",
            _ => "Content",
        };
        PageHost.Content = tag switch
        {
            "appearance" => SettingsPages.Appearance(Vm),
            "layout" => SettingsPages.Layout(Vm),
            "background" => SettingsPages.Background(Vm),
            "behavior" => SettingsPages.Behavior(Vm),
            _ => _content,
        };
        if (tag == "content") _content.OnShown();
        PageScroller.ChangeView(null, 0, null, disableAnimation: true);
    }

    // ------------------------------------------------------------ preview

    private async void OnPreview(byte[]? png, string? error)
    {
        PreviewBusy.IsActive = false;
        PreviewError.Visibility = ShowIf(error is not null);
        PreviewError.Text = error is null ? "" : "Preview failed: " + error;
        if (png is null) return;
        var bitmap = new BitmapImage();
        using var stream = new InMemoryRandomAccessStream();
        using (var writer = new DataWriter(stream.GetOutputStreamAt(0)))
        {
            writer.WriteBytes(png);
            await writer.StoreAsync();
            writer.DetachStream();
        }
        stream.Seek(0);
        await bitmap.SetSourceAsync(stream);
        PreviewImage.Source = bitmap;
    }

    // ------------------------------------------------------------ commands

    private async void OnOpen(object sender, RoutedEventArgs e)
    {
        if (!await ConfirmDiscardAsync()) return;
        if (await Dialogs.OpenAsync("Open a profile", ".json", ".bgi") is string path) await Vm.OpenAsync(path);
    }

    private async void OnSave(object sender, RoutedEventArgs e) => await Vm.SaveAsync();

    private async void OnSaveAs(object sender, RoutedEventArgs e)
    {
        if (await Dialogs.SaveAsync("Save profile as", Vm.SavePath, "DeskInfo profile", ".json") is string path)
            await Vm.SaveAsync(path);
    }

    private async void OnApply(object sender, RoutedEventArgs e) => await Vm.ApplyAsync();

    /// <summary>Asks what to do with unsaved changes. True to go on (saved or discarded).</summary>
    private async Task<bool> ConfirmDiscardAsync()
    {
        if (!Vm.IsDirty) return true;
        var dialog = new ContentDialog
        {
            XamlRoot = Root.XamlRoot,
            Title = "Save your changes?",
            Content = $"{System.IO.Path.GetFileName(Vm.SavePath)} has changes that aren't saved.",
            PrimaryButtonText = "Save",
            SecondaryButtonText = "Don't save",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
        };
        return await dialog.ShowAsync() switch
        {
            ContentDialogResult.Primary => await Vm.SaveAsync(),
            ContentDialogResult.Secondary => true,
            _ => false,
        };
    }

    private async void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (_closeConfirmed || !Vm.IsDirty) return;
        args.Cancel = true;
        if (await ConfirmDiscardAsync())
        {
            _closeConfirmed = true;
            Log.Info("Settings window closed");
            Close();
        }
    }
}
