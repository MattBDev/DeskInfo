using System.Diagnostics;
using DeskInfoSettings.Services;
using DeskInfoSettings.Text;
using DeskInfoSettings.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.UI;
using static DeskInfoSettings.Views.Ui;

namespace DeskInfoSettings.Views;

/// <summary>
/// The Appearance, Layout, Background and Behavior pages. Each is rebuilt from the current
/// config when a profile is opened, so they never show stale values.
/// </summary>
public static class SettingsPages
{
    private static readonly Color White = ColorText.White;

    public static UIElement Appearance(MainViewModel vm)
    {
        var c = vm.Config;
        Action changed = vm.Changed;
        return Page(
            Section("Text"),
            Card("\uE8D2", "Font", "Used for the title and every line, unless a line's text is formatted in the editor.",
                Font(vm.Fonts, c.Font, v => c.Font = v, changed), "FontFamily"),
            Card("\uE8E9", "Text size (pt)", null, Number(c.FontSize, 4, 72, v => c.FontSize = v, changed, 0.5), "FontSize"),
            Card("\uE8E9", "Title size (pt)", null, Number(c.TitleFontSize, 4, 144, v => c.TitleFontSize = v, changed, 1), "TitleFontSize"),
            Card("\uE8DD", "Values in bold", "Labels stay regular, like BgInfo.", Toggle(c.ValueBold, v => c.ValueBold = v, changed), "ValueBold"),
            Card("\uE81E", "Text shadow", "Keeps the text readable on light wallpapers.", Toggle(c.TextShadow, v => c.TextShadow = v, changed), "TextShadow"),
            Section("Colors"),
            Card("\uE790", "Title color", null, ColorButton(c.TitleColor, White, v => c.TitleColor = v, changed), "TitleColor"),
            Card("\uE790", "Label color", "The names on the left (User, OS…).", ColorButton(c.LabelColor, White, v => c.LabelColor = v, changed), "LabelColor"),
            Card("\uE790", "Value color", "The information itself.", ColorButton(c.ValueColor, White, v => c.ValueColor = v, changed), "ValueColor"),
            Section("Panel"),
            Card("\uE81E", "Panel color", "The rounded box behind the text. Set its alpha to 0 to turn it off.",
                ColorButton(c.PanelColor, Microsoft.UI.Colors.Black, v => c.PanelColor = v, changed), "PanelColor"),
            Card("\uE740", "Padding (px at 100%)", null, Number(c.PanelPadding, 0, 200, v => c.PanelPadding = v, changed), "PanelPadding"),
            Card("\uE71A", "Corner radius", null, Number(c.PanelCornerRadius, 0, 100, v => c.PanelCornerRadius = v, changed), "PanelCornerRadius"));
    }

    public static UIElement Layout(MainViewModel vm)
    {
        var c = vm.Config;
        Action changed = vm.Changed;
        // RadioButtons fill column by column, so this order draws a 3×3 map of the screen.
        (string Value, string Label)[] positions =
        [
            ("TopLeft", "Top left"), ("CenterLeft", "Middle left"), ("BottomLeft", "Bottom left"),
            ("TopCenter", "Top center"), ("Center", "Center"), ("BottomCenter", "Bottom center"),
            ("TopRight", "Top right"), ("CenterRight", "Middle right"), ("BottomRight", "Bottom right"),
        ];
        var radios = new RadioButtons { MaxColumns = 3 };
        foreach (var (_, label) in positions) radios.Items.Add(label);
        radios.SelectedIndex = Math.Max(0, Array.FindIndex(positions, p => p.Value.Equals(c.Position, StringComparison.OrdinalIgnoreCase)));
        radios.SelectionChanged += (_, _) =>
        {
            if (radios.SelectedIndex < 0) return;
            c.Position = positions[radios.SelectedIndex].Value;
            changed();
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(radios, "Position");

        var positionCard = Card("\uE8A1", "Position on the screen", "The text stays inside the work area, so it never sits under the taskbar.", null);
        var radiosCard = new CommunityToolkit.WinUI.Controls.SettingsCard { Content = radios, ContentAlignment = CommunityToolkit.WinUI.Controls.ContentAlignment.Left };

        return Page(
            Section("Where"),
            positionCard,
            radiosCard,
            Card("\uE740", "Margin", "Distance from the screen edge (px at 100%).", Number(c.Margin, 0, 1000, v => c.Margin = v, changed), "Margin"),
            Card("\uE7F4", "Monitors", "Every monitor gets its own image at its native resolution, with text scaled for its DPI.",
                Choice([("All", "All monitors"), ("Primary", "Primary monitor only")], c.Monitors, v => c.Monitors = v, changed), "Monitors"),
            Section("Size"),
            Card("\uE799", "Limit the text width", "In px at 100%; 0 = no limit. Values that don't fit are cut off with an ellipsis.",
                Number(c.TextWidthLimit, 0, 4000, v => c.TextWidthLimit = v, changed, 10), "TextWidthLimit"));
    }

    public static UIElement Background(MainViewModel vm)
    {
        var bg = vm.Config.Background;
        Action changed = vm.Changed;
        var imageCard = Card("\uEB9F", "Image", "C:\\Pictures\\wallpaper.jpg, or %PUBLIC%\\… for one shared by everyone.",
            PathPicker(bg.Image, "Choose a picture", () => Dialogs.OpenAsync("Background image", Dialogs.ImageTypes),
                v => bg.Image = v, changed), "BackgroundImage");
        var fitCard = Card("\uE9A6", "Fit", "How the image fills the screen.",
            Choice(Same("Fill", "Fit", "Stretch", "Center", "Tile", "Span"), bg.ImagePosition, v => bg.ImagePosition = v, changed), "ImagePosition");
        var colorCard = Card("\uE790", "Background color", "", ColorButton(bg.Color, Microsoft.UI.Colors.Black, v => bg.Color = v, changed), "BackgroundColor");

        void Show()
        {
            bool image = bg.Mode.Equals("Image", StringComparison.OrdinalIgnoreCase);
            bool wallpaper = bg.Mode.Equals("Wallpaper", StringComparison.OrdinalIgnoreCase);
            imageCard.Visibility = fitCard.Visibility = image ? Visibility.Visible : Visibility.Collapsed;
            colorCard.Description = wallpaper
                ? "Used when your wallpaper is a solid color, or while the picture can't be read."
                : image ? "Shows around the image when it doesn't cover the screen." : "The whole background.";
        }

        (string Value, string Label)[] modes =
        [
            ("Wallpaper", "Keep my wallpaper (Windows theme, slideshow or picture)"),
            ("Color", "A solid color"),
            ("Image", "A specific image"),
        ];
        var radios = new RadioButtons();
        foreach (var (_, label) in modes) radios.Items.Add(label);
        radios.SelectedIndex = Math.Max(0, Array.FindIndex(modes, m => m.Value.Equals(bg.Mode, StringComparison.OrdinalIgnoreCase)));
        radios.SelectionChanged += (_, _) =>
        {
            if (radios.SelectedIndex < 0) return;
            bg.Mode = modes[radios.SelectedIndex].Value;
            Show();
            changed();
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(radios, "BackgroundMode");
        Show();

        return Page(
            Section("Behind the text"),
            Card("\uE771", "Background", "DeskInfo draws on top of this.", null),
            new CommunityToolkit.WinUI.Controls.SettingsCard { Content = radios, ContentAlignment = CommunityToolkit.WinUI.Controls.ContentAlignment.Left },
            colorCard,
            imageCard,
            fitCard);
    }

    public static UIElement Behavior(MainViewModel vm)
    {
        var c = vm.Config;
        Action changed = vm.Changed;
        bool installed = vm.LogonCommand is not null;
        bool watching = vm.LogonCommand?.Contains("--watch", StringComparison.OrdinalIgnoreCase) == true;

        var logon = new ToggleSwitch { IsOn = installed };
        var watch = new ToggleSwitch { IsOn = watching, IsEnabled = installed };
        logon.Toggled += async (_, _) =>
        {
            watch.IsEnabled = logon.IsOn;
            await vm.SetLogonAsync(logon.IsOn, logon.IsOn && watch.IsOn);
        };
        watch.Toggled += async (_, _) =>
        {
            if (logon.IsOn) await vm.SetLogonAsync(true, watch.IsOn);
        };

        var export = c.Export;
        var exportExpander = Expander("ExportExpander", "\uE896", "Inventory export",
            "Like BgInfo's database option: each time the info is drawn, one row with every line is written to a file. A network share works.",
            Toggle(export.Enabled, v => export.Enabled = v, changed),
            Card("\uE8E5", "File", null, PathPicker(export.Path, @"\\server\share\inventory.csv",
                () => Dialogs.SaveAsync("Export inventory to", "inventory", export.Format == "Json" ? "JSON" : "CSV",
                    export.Format == "Json" ? ".json" : ".csv"),
                v => export.Path = v, changed), "ExportPath"),
            Card("\uE943", "Format", null, Choice(Same("Csv", "Json"), export.Format, v => export.Format = v, changed), "ExportFormat"),
            Card("\uE81C", "When the file exists", null,
                Choice([("Append", "Add a row"), ("Overwrite", "Replace it")], export.Mode, v => export.Mode = v, changed), "ExportMode"));
        exportExpander.IsExpanded = export.Enabled;

        var tools = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        tools.Children.Add(Button("Open log", "\uE9F9", () => Open(Log.FilePath), "OpenLog"));
        tools.Children.Add(Button("Open settings folder", "\uE838", () =>
        {
            if (vm.ProfileDir is string dir) { Directory.CreateDirectory(dir); Open(dir); }
        }, "OpenFolder"));

        return Page(
            Section("Startup"),
            Card("\uE7E8", "Draw the info when I sign in", null, logon, "RunAtLogon"),
            Card("\uE895", "Keep it up to date",
                "Redraws on dock/undock, resolution, network and wallpaper changes. Costs about 1.4 MB of memory and no CPU while idle; it's what fixes a shrunken, tiled wallpaper after docking.",
                watch, "Watch"),
            Card("\uE916", "Also redraw every N minutes", "0 = only when something changes.",
                Number(c.RefreshMinutes, 0, 1440, v => c.RefreshMinutes = (int)Math.Round(v), changed), "RefreshMinutes"),
            Card("\uE7E7", "Show a notification-area icon while watching", null, Toggle(c.TrayIcon, v => c.TrayIcon = v, changed), "TrayIcon"),
            Section("Inventory"),
            exportExpander,
            Section("Wallpaper"),
            Card("\uE777", "Put my original wallpaper back", "DeskInfo stays installed; the next redraw draws the info again.",
                Button("Restore", "\uE777", () => _ = vm.RestoreAsync(), "RestoreButton"), "Restore"),
            Section("Troubleshooting"),
            Card("\uE90F", "Log and settings files", Log.FilePath, tools));
    }

    private static void Open(string path)
    {
        try
        {
            Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
        }
        catch (Exception e) when (e is System.ComponentModel.Win32Exception or IOException)
        {
            Log.Warn($"Couldn't open {path}: {e.Message}");
        }
    }
}
