using CommunityToolkit.WinUI.Controls;
using DeskInfoSettings.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.UI;

namespace DeskInfoSettings.Views;

/// <summary>
/// Small factory functions for the settings pages, built in code so every row looks the same:
/// a Windows 11 <see cref="SettingsCard"/> with an icon, a title, a one-line explanation and its
/// control on the right. Each control writes its value back through a setter and then calls
/// <c>changed</c>, which refreshes the preview.
/// </summary>
public static class Ui
{
    public const double PageMaxWidth = 1000;

    /// <summary>A page: its sections stacked with the spacing Windows Settings uses.</summary>
    public static StackPanel Page(params UIElement[] children)
    {
        var panel = new StackPanel { Spacing = 4, MaxWidth = PageMaxWidth, Padding = new Thickness(0, 0, 0, 32) };
        foreach (var c in children) panel.Children.Add(c);
        return panel;
    }

    public static TextBlock Section(string text) => new()
    {
        Text = text,
        Style = (Style)Application.Current.Resources["BodyStrongTextBlockStyle"],
        Margin = new Thickness(1, 24, 0, 6),
    };

    public static SettingsCard Card(string glyph, string header, string? description, FrameworkElement? content, string? id = null)
    {
        var card = new SettingsCard
        {
            Header = header,
            Description = description!,
            HeaderIcon = Icon(glyph),
            Content = content!,
        };
        if (content is not null)
        {
            AutomationProperties.SetName(content, header);
            if (id is not null) AutomationProperties.SetAutomationId(content, id);
        }
        return card;
    }

    public static SettingsExpander Expander(string id, string glyph, string header, string? description, FrameworkElement? content, params UIElement[] items)
    {
        var expander = new SettingsExpander
        {
            Header = header,
            Description = description!,
            HeaderIcon = Icon(glyph),
            Content = content!,
        };
        AutomationProperties.SetAutomationId(expander, id);
        foreach (var item in items) expander.Items.Add(item);
        return expander;
    }

    public static FontIcon Icon(string glyph) => new() { Glyph = glyph };

    public static ToggleSwitch Toggle(bool value, Action<bool> set, Action changed)
    {
        var t = new ToggleSwitch { IsOn = value };
        t.Toggled += (_, _) => { set(t.IsOn); changed(); };
        return t;
    }

    public static NumberBox Number(double value, double min, double max, Action<double> set, Action changed, double step = 1)
    {
        var n = new NumberBox
        {
            Value = value,
            Minimum = min,
            Maximum = max,
            SmallChange = step,
            LargeChange = step * 10,
            SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline,
            MinWidth = 140,
        };
        n.ValueChanged += (_, e) =>
        {
            if (double.IsNaN(e.NewValue)) { n.Value = e.OldValue; return; }
            set(e.NewValue);
            changed();
        };
        return n;
    }

    /// <summary>A drop-down of (value, label) pairs; unknown values show as their own entry.</summary>
    public static ComboBox Choice((string Value, string Label)[] options, string current, Action<string> set, Action changed)
    {
        var combo = new ComboBox { MinWidth = 180 };
        foreach (var (_, label) in options) combo.Items.Add(label);
        int index = Array.FindIndex(options, o => o.Value.Equals(current, StringComparison.OrdinalIgnoreCase));
        combo.SelectedIndex = Math.Max(0, index);
        combo.SelectionChanged += (_, _) =>
        {
            if (combo.SelectedIndex < 0) return;
            set(options[combo.SelectedIndex].Value);
            changed();
        };
        return combo;
    }

    public static (string Value, string Label)[] Same(params string[] values) => values.Select(v => (v, v)).ToArray();

    /// <summary>A font picker: installed fonts, and any name can be typed.</summary>
    public static ComboBox Font(List<string> fonts, string current, Action<string> set, Action changed)
    {
        var combo = new ComboBox { IsEditable = true, MinWidth = 220 };
        foreach (var name in fonts) combo.Items.Add(name);
        combo.Text = current;
        if (fonts.Contains(current)) combo.SelectedItem = current;
        void Commit(string? name)
        {
            if (string.IsNullOrWhiteSpace(name)) return;
            set(name.Trim());
            changed();
        }
        combo.SelectionChanged += (_, _) => { if (combo.SelectedItem is string s) Commit(s); };
        combo.TextSubmitted += (_, e) => Commit(e.Text);
        return combo;
    }

    public static TextBox Text(string value, string? placeholder, Action<string> set, Action changed, double minWidth = 260)
    {
        var box = new TextBox { Text = value, PlaceholderText = placeholder, MinWidth = minWidth };
        box.TextChanged += (_, _) => { set(box.Text); changed(); };
        return box;
    }

    /// <summary>A colour swatch button that opens a colour picker (with transparency).</summary>
    public static Button ColorButton(string value, Color fallback, Action<string> set, Action changed)
    {
        var color = ColorText.Parse(value, fallback);
        var swatchBrush = new SolidColorBrush(color);
        var label = new TextBlock { Text = ColorText.ToText(color), VerticalAlignment = VerticalAlignment.Center, FontFamily = new FontFamily("Consolas") };
        var swatch = new Border
        {
            Width = 24,
            Height = 24,
            CornerRadius = new CornerRadius(4),
            Background = swatchBrush,
            BorderThickness = new Thickness(1),
            BorderBrush = (Brush)Application.Current.Resources["ControlStrokeColorDefaultBrush"],
        };
        var button = new Button
        {
            Content = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 10, Children = { swatch, label } },
            Padding = new Thickness(6, 4, 10, 4),
        };
        var picker = new ColorPicker
        {
            Color = color,
            IsAlphaEnabled = true,
            IsMoreButtonVisible = false,
            IsColorPreviewVisible = true,
            IsHexInputVisible = true,
        };
        picker.ColorChanged += (_, e) =>
        {
            swatchBrush.Color = e.NewColor;
            label.Text = ColorText.ToText(e.NewColor);
            set(ColorText.ToText(e.NewColor));
            changed();
        };
        button.Flyout = new Flyout { Content = picker };
        return button;
    }

    /// <summary>A path box with a Browse button.</summary>
    public static FrameworkElement PathPicker(string value, string placeholder, Func<Task<string?>> browse, Action<string> set, Action changed)
    {
        var box = Text(value, placeholder, set, changed, 300);
        var button = new Button { Content = "Browse…" };
        button.Click += async (_, _) =>
        {
            if (await browse() is string path) box.Text = path;
        };
        var grid = new Grid { ColumnSpacing = 8 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(button, 1);
        grid.Children.Add(box);
        grid.Children.Add(button);
        return grid;
    }

    public static Button Button(string text, string glyph, Action click, string id, bool accent = false)
    {
        var b = new Button
        {
            Content = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                Spacing = 8,
                Children = { new FontIcon { Glyph = glyph, FontSize = 14 }, new TextBlock { Text = text } },
            },
        };
        if (accent) b.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
        b.Click += (_, _) => click();
        AutomationProperties.SetName(b, text);
        AutomationProperties.SetAutomationId(b, id);
        return b;
    }
}
