using Windows.UI;

namespace DeskInfoSettings.Editor;

/// <summary>
/// Remembers how the editor shows fonts and colours, so reading the text back gives what the
/// config said, not the editor's version of it. Two things change on the way in:
/// <list type="bullet">
/// <item>Fonts: the editor may substitute a family (Windows 11 shows "Segoe UI" as
/// "Segoe UI Variable").</item>
/// <item>Colours: the editor can't draw see-through text, so a colour with alpha is shown as it
/// looks on the desktop panel (blended over <see cref="Surface"/>).</item>
/// </list>
/// Without this every untouched line would come back "formatted" with the editor's values.
/// </summary>
public sealed class DisplayMap
{
    private readonly Dictionary<string, string> _fonts = new(StringComparer.OrdinalIgnoreCase);
    private readonly HashSet<string> _requested = new(StringComparer.OrdinalIgnoreCase);
    private readonly Dictionary<Color, Color> _colors = new();

    /// <summary>The colour behind the text (the panel colour over the desktop).</summary>
    public Color Surface { get; set; } = Color.FromArgb(255, 32, 36, 44);

    /// <summary>The colour to show for <paramref name="real"/>.</summary>
    public Color Show(Color real)
    {
        if (real.A == 255) return real;
        double a = real.A / 255.0;
        byte Mix(byte t, byte b) => (byte)Math.Round(t * a + b * (1 - a));
        var shown = Color.FromArgb(255, Mix(real.R, Surface.R), Mix(real.G, Surface.G), Mix(real.B, Surface.B));
        _colors[shown] = real;
        return shown;
    }

    /// <summary>The config colour behind a shown colour.</summary>
    public Color Real(Color shown) => _colors.TryGetValue(shown, out var real) ? real : shown;

    /// <summary>Notes that asking for <paramref name="requested"/> showed <paramref name="shown"/>.</summary>
    public void RecordFont(string requested, string shown)
    {
        if (!string.IsNullOrEmpty(requested)) _requested.Add(requested);
        if (!string.IsNullOrEmpty(shown) && !shown.Equals(requested, StringComparison.OrdinalIgnoreCase))
            _fonts[shown] = requested;
    }

    /// <summary>The font name the config used for a shown font.</summary>
    /// <remarks>
    /// The editor may only switch to its substitute later, when it lays the text out, so besides
    /// exact matches a shown name that extends a requested one ("Segoe UI Variable" for "Segoe UI")
    /// maps back to it. The longest requested name wins, so "Segoe UI Black" stays itself.
    /// </remarks>
    public string RealFont(string shown)
    {
        if (string.IsNullOrEmpty(shown) || _requested.Contains(shown)) return shown;
        if (_fonts.TryGetValue(shown, out var real)) return real;
        return _requested
            .Where(r => shown.StartsWith(r + " ", StringComparison.OrdinalIgnoreCase))
            .OrderByDescending(r => r.Length)
            .FirstOrDefault() ?? shown;
    }
}
