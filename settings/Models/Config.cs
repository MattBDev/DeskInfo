using System.Collections.ObjectModel;
using System.Text.Json;
using System.Text.Json.Serialization;
using CommunityToolkit.Mvvm.ComponentModel;

namespace DeskInfoSettings.Models;

/// <summary>
/// Everything in <c>config.json</c>. Mirrors <c>engine/src/config.rs</c>, which owns the format:
/// same camelCase keys, same defaults. The engine reads every key as optional, so a field this
/// app doesn't know is kept in <see cref="Extra"/> and written back unchanged.
/// </summary>
/// <remarks>
/// The classes are observable (CommunityToolkit.Mvvm generates the property-changed plumbing
/// from the <c>[ObservableProperty]</c> fields), so pages bind straight to them with
/// <c>x:Bind ... Mode=TwoWay</c> and the view model hears every edit.
/// </remarks>
public sealed partial class Config : ObservableObject
{
    // ---- layout
    [ObservableProperty] public partial string Position { get; set; } = "TopRight";
    [ObservableProperty] public partial double Margin { get; set; } = 24;
    [ObservableProperty] public partial string Monitors { get; set; } = "All";
    [ObservableProperty] public partial double TextWidthLimit { get; set; }

    // ---- typography
    [ObservableProperty] public partial string Font { get; set; } = "Segoe UI";
    [ObservableProperty] public partial double FontSize { get; set; } = 10;
    [ObservableProperty] public partial double TitleFontSize { get; set; } = 20;
    [ObservableProperty] public partial string TitleColor { get; set; } = "#FFFFFFFF";
    [ObservableProperty] public partial string TitleAlign { get; set; } = "Left";
    [ObservableProperty] public partial string LabelColor { get; set; } = "#B4FFFFFF";
    [ObservableProperty] public partial string ValueColor { get; set; } = "#FFFFFFFF";
    [ObservableProperty] public partial bool ValueBold { get; set; } = true;
    [ObservableProperty] public partial bool TextShadow { get; set; } = true;

    // ---- panel
    [ObservableProperty] public partial string PanelColor { get; set; } = "#73000000";
    [ObservableProperty] public partial double PanelPadding { get; set; } = 16;
    [ObservableProperty] public partial double PanelCornerRadius { get; set; } = 10;

    // ---- content
    [ObservableProperty] public partial string Title { get; set; } = "{ComputerName}";
    public ObservableCollection<Line> Lines { get; set; } = DefaultLines();
    [ObservableProperty] public partial bool HideEmptyLines { get; set; } = true;
    [ObservableProperty] public partial bool HideVirtualAdapters { get; set; } = true;

    // ---- background and behaviour
    public Background Background { get; set; } = new();
    [ObservableProperty] public partial int RefreshMinutes { get; set; }
    [ObservableProperty] public partial bool TrayIcon { get; set; }
    public Export Export { get; set; } = new();

    /// <summary>Keys this app doesn't model (for example version-1 keys); saved as they were.</summary>
    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }

    /// <summary>The lines a new profile starts with (same as the engine's <c>default_lines</c>).</summary>
    public static ObservableCollection<Line> DefaultLines() =>
    [
        new("User", @"{Domain}\{UserName}"),
        new("OS", "{OS} {OSVersion}"),
        new("Boot time", "{BootTime}"),
        new("Uptime", "{Uptime}"),
        new("IP address", "{IPv4}"),
        new("Gateway", "{Gateway}"),
        new("DNS", "{DNS}"),
        new("MAC", "{MAC}"),
        new("CPU", "{CPU}"),
        new("Memory", "{Memory}"),
        new("Disks", "{Disks}"),
        new("Model", "{Manufacturer} {Model}"),
        new("Serial", "{Serial}"),
        new("Logon server", "{LogonServer}"),
        new("Updated", "{Timestamp}"),
    ];

    /// <summary>Reads a config. Throws <see cref="JsonException"/> if the text isn't valid.</summary>
    public static Config FromJson(string json) =>
        JsonSerializer.Deserialize(json.TrimStart('﻿'), ConfigJson.Default.Config) ?? new Config();

    /// <summary>Writes the config as indented JSON, the way the engine writes it.</summary>
    public string ToJson() => JsonSerializer.Serialize(this, ConfigJson.Default.Config);

    /// <summary>A deep copy (through JSON, so it can't miss a field).</summary>
    public Config Clone() => FromJson(ToJson());
}

/// <summary>One line of the panel: a label and a value that may hold <c>{Tokens}</c>.</summary>
public sealed class Line
{
    public Line() { }

    public Line(string label, string value)
    {
        Label = label;
        Value = value;
    }

    public string Label { get; set; } = "";
    public string Value { get; set; } = "";

    /// <summary>"Line" (empty), "Separator" or "Spacer".</summary>
    [JsonPropertyName("type")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingDefault)]
    public string? Kind { get; set; }

    /// <summary>Show at most this many values for multi-value fields. 0 = all.</summary>
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingDefault)]
    public int MaxValues { get; set; }

    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public LineStyle? Style { get; set; }

    [JsonExtensionData]
    public Dictionary<string, JsonElement>? Extra { get; set; }

    [JsonIgnore] public bool IsSeparator => string.Equals(Kind, "Separator", StringComparison.OrdinalIgnoreCase);
    [JsonIgnore] public bool IsSpacer => string.Equals(Kind, "Spacer", StringComparison.OrdinalIgnoreCase);
}

/// <summary>
/// Per-line changes to the panel-wide style. <c>null</c> means "use the panel's setting".
/// New edits keep only <see cref="Align"/> and <see cref="Bullet"/> here; character formatting
/// is written as <c>{style:...}</c> spans in the text (see <c>Text/Markup.cs</c>).
/// </summary>
public sealed class LineStyle
{
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string? Font { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public double? FontSize { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public bool? Bold { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public bool? Italic { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public bool? Underline { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string? Color { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string? LabelColor { get; set; }
    /// <summary>Left (label and value in columns), Center or Right.</summary>
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string? Align { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public bool? Bullet { get; set; }

    [JsonIgnore]
    public bool IsEmpty =>
        Font is null && FontSize is null && Bold is null && Italic is null && Underline is null
        && Color is null && LabelColor is null && Align is null && Bullet is null;
}

/// <summary>What goes behind the panel.</summary>
public sealed partial class Background : ObservableObject
{
    /// <summary>"Wallpaper", "Color" or "Image".</summary>
    [ObservableProperty] public partial string Mode { get; set; } = "Wallpaper";
    [ObservableProperty] public partial string Color { get; set; } = "#FF1F2A44";
    [ObservableProperty] public partial string Image { get; set; } = "";
    /// <summary>Fill, Fit, Stretch, Center, Tile or Span.</summary>
    [ObservableProperty] public partial string ImagePosition { get; set; } = "Fill";
}

/// <summary>The inventory export: one row per computer (or per run) in a CSV or JSON file.</summary>
public sealed partial class Export : ObservableObject
{
    [ObservableProperty] public partial bool Enabled { get; set; }
    [ObservableProperty] public partial string Path { get; set; } = "";
    /// <summary>"Csv" or "Json".</summary>
    [ObservableProperty] public partial string Format { get; set; } = "Csv";
    /// <summary>"Append" or "Overwrite".</summary>
    [ObservableProperty] public partial string Mode { get; set; } = "Append";
}

/// <summary>
/// Source-generated JSON for the config. Reflection-free, so it works with Native AOT and
/// trimming.
/// </summary>
[JsonSourceGenerationOptions(
    WriteIndented = true,
    PropertyNamingPolicy = JsonKnownNamingPolicy.CamelCase,
    PropertyNameCaseInsensitive = true,
    ReadCommentHandling = JsonCommentHandling.Skip,
    AllowTrailingCommas = true,
    NumberHandling = JsonNumberHandling.AllowReadingFromString)]
[JsonSerializable(typeof(Config))]
internal sealed partial class ConfigJson : JsonSerializerContext;
