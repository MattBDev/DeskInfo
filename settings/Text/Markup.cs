using System.Globalization;
using System.Text;

namespace DeskInfoSettings.Text;

/// <summary>
/// Reading and writing the markup inside a line's text, in step with the engine's
/// <c>engine/src/template.rs</c>:
/// <code>
/// {Name} {kind:arg}       a field: kept as text, the engine fills it in
/// {picture:path|width=N}  a picture
/// {style:b|i|font=X} ... {/style}   formatting for the text in between
/// {{ and }}               a literal { or }
/// </code>
/// The settings window only needs to tell pictures and styles apart from everything else; fields
/// and literals pass through as text.
/// </summary>
public static class Markup
{
    /// <summary>One piece of a line's text.</summary>
    public abstract record Piece;

    /// <summary>Text, including fields like <c>{IPv4}</c> and escaped braces, exactly as written.</summary>
    public sealed record TextPiece(string Text) : Piece;

    public sealed record PicturePiece(PictureRef Picture) : Piece;

    public sealed record StyleStart(SpanStyle Style) : Piece;

    public sealed record StyleEnd : Piece;

    /// <summary>Splits a line's text into pieces. Same token rules as the engine's parser.</summary>
    public static List<Piece> Parse(string template)
    {
        var pieces = new List<Piece>();
        var text = new StringBuilder();
        void Flush()
        {
            if (text.Length > 0)
            {
                pieces.Add(new TextPiece(text.ToString()));
                text.Clear();
            }
        }

        int i = 0;
        while (i < template.Length)
        {
            char c = template[i];
            if ((c == '{' || c == '}') && i + 1 < template.Length && template[i + 1] == c)
            {
                text.Append(c).Append(c); // a literal brace stays escaped
                i += 2;
                continue;
            }
            if (c == '{' && string.CompareOrdinal(template, i, "{/style}", 0, 8) == 0)
            {
                Flush();
                pieces.Add(new StyleEnd());
                i += 8;
                continue;
            }
            if (c == '{' && TokenEnd(template, i) is int end)
            {
                string token = template.Substring(i + 1, end - i - 1);
                if (token.StartsWith("picture:", StringComparison.Ordinal))
                {
                    Flush();
                    pieces.Add(new PicturePiece(PictureRef.Parse(token["picture:".Length..])));
                }
                else if (token.StartsWith("style:", StringComparison.Ordinal))
                {
                    Flush();
                    pieces.Add(new StyleStart(SpanStyle.Parse(token["style:".Length..])));
                }
                else
                {
                    text.Append(template, i, end - i + 1);
                }
                i = end + 1;
                continue;
            }
            text.Append(c);
            i++;
        }
        Flush();
        return pieces;
    }

    /// <summary>
    /// Where the token starting at <paramref name="start"/> ends (the index of its <c>}</c>), or
    /// null if it isn't a token: a name of letters, digits and <c>_</c>, then <c>}</c> or
    /// <c>:</c> and anything up to the next <c>}</c>.
    /// </summary>
    private static int? TokenEnd(string s, int start)
    {
        int i = start + 1;
        while (i < s.Length && (char.IsAsciiLetterOrDigit(s[i]) || s[i] == '_')) i++;
        int nameLength = i - start - 1;
        if (nameLength == 0 || i >= s.Length) return null;
        if (s[i] == '}') return i;
        if (s[i] != ':') return null;
        int close = s.IndexOf('}', i + 1);
        return close > i + 1 ? close : null;
    }

    /// <summary>The text with pictures shown as "[picture: name]" and styles removed.</summary>
    public static string ToPlainText(string template)
    {
        var sb = new StringBuilder();
        foreach (var piece in Parse(template))
        {
            switch (piece)
            {
                case TextPiece t: sb.Append(t.Text); break;
                case PicturePiece p: sb.Append("[picture: ").Append(Path.GetFileName(p.Picture.Path)).Append(']'); break;
            }
        }
        return sb.ToString();
    }

    /// <summary>Changes every picture token in <paramref name="template"/>; the rest is kept.</summary>
    public static string MapPictures(string template, Func<PictureRef, PictureRef> change)
    {
        if (!template.Contains("{picture:", StringComparison.Ordinal)) return template;
        var sb = new StringBuilder();
        foreach (var piece in Parse(template))
        {
            sb.Append(piece switch
            {
                TextPiece t => t.Text,
                PicturePiece p => change(p.Picture).ToToken(),
                StyleStart s => s.Style.ToToken(),
                _ => "{/style}",
            });
        }
        return sb.ToString();
    }
}

/// <summary>A <c>{picture:...}</c> token: path, width in pixels at 100 % (0 = own size), see-through.</summary>
public sealed record PictureRef(string Path, double Width = 0, bool Transparent = false)
{
    public static PictureRef Parse(string arg)
    {
        var parts = arg.Split('|');
        double width = 0;
        bool transparent = false;
        foreach (var raw in parts.Skip(1))
        {
            var option = raw.Trim();
            if (option.Equals("transparent", StringComparison.OrdinalIgnoreCase))
            {
                transparent = true;
            }
            else if (option.Split('=', 2) is [var key, var value]
                     && key.Trim().Equals("width", StringComparison.OrdinalIgnoreCase)
                     && double.TryParse(value.Trim(), NumberStyles.Float, CultureInfo.InvariantCulture, out var w))
            {
                width = Math.Max(0, w);
            }
        }
        return new PictureRef(parts[0].Trim(), width, transparent);
    }

    public string ToToken()
    {
        var sb = new StringBuilder("{picture:").Append(Path);
        if (Width > 0) sb.Append("|width=").Append(Width.ToString(CultureInfo.InvariantCulture));
        if (Transparent) sb.Append("|transparent");
        return sb.Append('}').ToString();
    }
}

/// <summary>
/// The options of a <c>{style:...}</c> token. <c>null</c> keeps the surrounding style. Same
/// syntax as the engine's <c>SpanStyle</c>.
/// </summary>
public sealed record SpanStyle
{
    public bool? Bold { get; init; }
    public bool? Italic { get; init; }
    public bool? Underline { get; init; }
    public string? Font { get; init; }
    /// <summary>Points.</summary>
    public double? Size { get; init; }
    /// <summary>As in the config: <c>#AARRGGBB</c>.</summary>
    public string? Color { get; init; }

    public bool IsEmpty => this == new SpanStyle();

    public static SpanStyle Parse(string arg)
    {
        var style = new SpanStyle();
        foreach (var raw in arg.Split('|'))
        {
            var option = raw.Trim();
            var eq = option.IndexOf('=');
            string key = (eq < 0 ? option : option[..eq]).Trim().ToLowerInvariant();
            string? value = eq < 0 ? null : option[(eq + 1)..].Trim();
            bool on = value is null || value is not ("0" or "false" or "off" or "no");
            style = key switch
            {
                "b" or "bold" => style with { Bold = on },
                "i" or "italic" => style with { Italic = on },
                "u" or "underline" => style with { Underline = on },
                "font" when !string.IsNullOrEmpty(value) => style with { Font = value },
                "size" when double.TryParse(value, NumberStyles.Float, CultureInfo.InvariantCulture, out var s) && s > 0
                    => style with { Size = s },
                "color" when !string.IsNullOrEmpty(value) => style with { Color = value },
                _ => style,
            };
        }
        return style;
    }

    public string ToToken()
    {
        var options = new List<string>();
        static string? Flag(string name, bool? v) => v switch { true => name, false => name + "=0", _ => null };
        foreach (var f in new[] { Flag("b", Bold), Flag("i", Italic), Flag("u", Underline) })
            if (f is not null) options.Add(f);
        if (Font is not null) options.Add("font=" + Font);
        if (Size is double size) options.Add("size=" + Math.Round(size, 1).ToString(CultureInfo.InvariantCulture));
        if (Color is not null) options.Add("color=" + Color);
        return "{style:" + string.Join("|", options) + "}";
    }
}
