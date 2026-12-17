using System.Globalization;
using Windows.UI;

namespace DeskInfoSettings.Text;

/// <summary>
/// Colours as the config writes them: <c>#AARRGGBB</c>, <c>#RRGGBB</c> or a few names. Same
/// rules as the engine's <c>config::parse_color</c>, so what the app shows is what gets drawn.
/// </summary>
public static class ColorText
{
    public static Color Parse(string? text, Color fallback)
    {
        var t = (text ?? "").Trim().TrimStart('#');
        bool Hex(int i, out byte b) => byte.TryParse(t.AsSpan(i, 2), NumberStyles.HexNumber, null, out b);
        if (t.Length == 6 && Hex(0, out var r) && Hex(2, out var g) && Hex(4, out var bl))
            return Color.FromArgb(255, r, g, bl);
        if (t.Length == 8 && Hex(0, out var a) && Hex(2, out var r2) && Hex(4, out var g2) && Hex(6, out var b2))
            return Color.FromArgb(a, r2, g2, b2);
        return t.ToLowerInvariant() switch
        {
            "white" => Color.FromArgb(255, 255, 255, 255),
            "black" => Color.FromArgb(255, 0, 0, 0),
            "transparent" or "none" => Color.FromArgb(0, 0, 0, 0),
            "red" => Color.FromArgb(255, 255, 0, 0),
            "green" => Color.FromArgb(255, 0, 128, 0),
            "blue" => Color.FromArgb(255, 0, 0, 255),
            "yellow" => Color.FromArgb(255, 255, 255, 0),
            "gray" or "grey" => Color.FromArgb(255, 128, 128, 128),
            _ => fallback,
        };
    }

    public static string ToText(Color c) => $"#{c.A:X2}{c.R:X2}{c.G:X2}{c.B:X2}";

    public static readonly Color White = Color.FromArgb(255, 255, 255, 255);
}
