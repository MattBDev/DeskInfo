using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using DeskInfoSettings.Services;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics;

namespace DeskInfoSettings.Views;

/// <summary>
/// BgInfo's "current values" popup: what each line shows right now (from
/// <c>DeskInfo.exe --info-json</c>), selectable, with a Copy button.
/// </summary>
public sealed partial class InfoWindow : Window
{
    private readonly StackPanel _rows = new() { Spacing = 2 };
    private readonly TextBlock _heading = new() { Style = (Style)Application.Current.Resources["TitleTextBlockStyle"] };
    private string _plain = "";

    public InfoWindow(IEngine engine, string configPath)
    {
        Title = "DeskInfo — current values";
        ExtendsContentIntoTitleBar = true;
        SystemBackdrop = new MicaBackdrop();
        AppWindow.SetIcon("Assets/AppIcon.ico");

        var copy = new Button { Content = "Copy", Style = (Style)Application.Current.Resources["AccentButtonStyle"] };
        AutomationProperties.SetAutomationId(copy, "Copy");
        copy.Click += (_, _) =>
        {
            var data = new DataPackage();
            data.SetText(_plain);
            Clipboard.SetContent(data);
            copy.Content = "Copied";
        };
        var close = new Button { Content = "Close" };
        close.Click += (_, _) => Close();
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, HorizontalAlignment = HorizontalAlignment.Right, Children = { copy, close } };

        var root = new Grid { Padding = new Thickness(24, 40, 24, 20), RowSpacing = 12 };
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var scroller = new ScrollViewer { Content = _rows };
        Grid.SetRow(scroller, 1);
        Grid.SetRow(buttons, 2);
        root.Children.Add(_heading);
        root.Children.Add(scroller);
        root.Children.Add(buttons);
        Content = root;
        _heading.Text = "Reading…";

        var hwnd = WinRT.Interop.WindowNative.GetWindowHandle(this);
        double scale = GetDpiForWindow(hwnd) / 96.0;
        AppWindow.Resize(new SizeInt32((int)(620 * scale), (int)(640 * scale)));
        _ = LoadAsync(engine, configPath);
    }

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr hwnd);

    private async Task LoadAsync(IEngine engine, string configPath)
    {
        try
        {
            using var doc = JsonDocument.Parse(await engine.RunAsync(["--info-json"], configPath));
            var root = doc.RootElement;
            string title = root.TryGetProperty("title", out var t) ? t.GetString() ?? "" : "";
            _heading.Text = title.Length > 0 ? title : "Current values";
            var plain = new StringBuilder(title.Length > 0 ? title + "\n\n" : "");
            var grid = new Grid { ColumnSpacing = 24, RowSpacing = 6 };
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            int row = 0;
            foreach (var r in root.GetProperty("rows").EnumerateArray())
            {
                string type = r.TryGetProperty("type", out var ty) ? ty.GetString() ?? "" : "";
                string label = r.GetProperty("label").GetString() ?? "";
                string value = r.GetProperty("value").GetString() ?? "";
                grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                if (type is "Separator" or "Spacer")
                {
                    var gap = new Border { Height = type == "Separator" ? 1 : 8, Margin = new Thickness(0, 4, 0, 4) };
                    if (type == "Separator") gap.Background = (Brush)Application.Current.Resources["DividerStrokeColorDefaultBrush"];
                    Grid.SetRow(gap, row);
                    Grid.SetColumnSpan(gap, 2);
                    grid.Children.Add(gap);
                    plain.AppendLine();
                }
                else
                {
                    var l = new TextBlock { Text = label, Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"], IsTextSelectionEnabled = true };
                    var v = new TextBlock { Text = value, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };
                    Grid.SetRow(l, row);
                    Grid.SetRow(v, row);
                    Grid.SetColumn(v, 1);
                    grid.Children.Add(l);
                    grid.Children.Add(v);
                    plain.Append(label).Append('\t').AppendLine(value.Replace("\n", "\n\t"));
                }
                row++;
            }
            _rows.Children.Add(grid);
            _plain = plain.ToString();
        }
        catch (Exception e) when (e is EngineException or JsonException or KeyNotFoundException)
        {
            _heading.Text = "Couldn't read the values";
            _rows.Children.Add(new TextBlock { Text = e.Message, TextWrapping = TextWrapping.Wrap });
        }
    }
}
