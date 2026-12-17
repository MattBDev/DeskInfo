using System.Text;
using System.Text.RegularExpressions;
using DeskInfoSettings.Models;
using DeskInfoSettings.Text;
using Microsoft.UI.Text;
using Windows.UI;

namespace DeskInfoSettings.Editor;

/// <summary>How a piece of text looks in the editor (and on the desktop).</summary>
public sealed record TextLook(string Font, double Size, bool Bold, bool Italic, bool Underline, Color Color)
{
    /// <summary>This look with a <c>{style:...}</c> span's changes applied.</summary>
    public TextLook With(SpanStyle s) => this with
    {
        Bold = s.Bold ?? Bold,
        Italic = s.Italic ?? Italic,
        Underline = s.Underline ?? Underline,
        Font = s.Font ?? Font,
        Size = s.Size ?? Size,
        Color = s.Color is null ? Color : ColorText.Parse(s.Color, Color),
    };

    /// <summary>The span that turns <paramref name="baseLook"/> into this look (empty if they match).</summary>
    public SpanStyle DiffFrom(TextLook baseLook) => new()
    {
        Bold = Bold != baseLook.Bold ? Bold : null,
        Italic = Italic != baseLook.Italic ? Italic : null,
        Underline = Underline != baseLook.Underline ? Underline : null,
        Font = !string.Equals(Font, baseLook.Font, StringComparison.OrdinalIgnoreCase) ? Font : null,
        Size = Math.Abs(Size - baseLook.Size) > 0.05 ? Math.Round(Size, 1) : null,
        Color = Color != baseLook.Color ? ColorText.ToText(Color) : null,
    };
}

/// <summary>The panel-wide looks a line starts from: what "no formatting" means.</summary>
public sealed record PanelLooks(TextLook Title, TextLook Label, TextLook Value)
{
    public static PanelLooks From(Config c)
    {
        var label = new TextLook(c.Font, c.FontSize, false, false, false,
            ColorText.Parse(c.LabelColor, Color.FromArgb(180, 255, 255, 255)));
        var value = label with { Bold = c.ValueBold, Color = ColorText.Parse(c.ValueColor, ColorText.White) };
        var title = new TextLook(c.Font, c.TitleFontSize, true, false, false, ColorText.Parse(c.TitleColor, ColorText.White));
        return new PanelLooks(title, label, value);
    }
}

/// <summary>
/// Converts between the config's lines and the rich-text editor's document, so the editor can
/// work like BgInfo's: one paragraph per line, a Tab between label and value, character
/// formatting stored as <c>{style:...}</c> spans and pictures as <c>{picture:...}</c> tokens.
/// </summary>
/// <remarks>
/// Adapter between two models: the document (paragraphs of formatted runs, pictures as embedded
/// objects whose alt text is their token) and the config (lines of markup). Conventions:
/// <list type="bullet">
/// <item>An empty paragraph is a spacer line; one of only dashes (<c>---</c>) is a separator.</item>
/// <item>A paragraph with no Tab is a value with no label.</item>
/// <item>A bulleted paragraph sets <c>style.bullet</c>; centred/right sets <c>style.align</c>.</item>
/// </list>
/// Formatting that matches the panel's defaults (<see cref="Looks"/>) writes no markup, so
/// changing the panel's font later still changes every line that wasn't formatted by hand.
/// </remarks>
public sealed partial class LineDocument(PictureStore pictures, DisplayMap map)
{
    /// <summary>What a separator line shows as in the editor.</summary>
    public const string SeparatorText = "────────────";

    /// <summary>A field or other token (kept whole when formatting), or an escaped brace.</summary>
    [GeneratedRegex(@"\{\{|\}\}|\{/style\}|\{[A-Za-z0-9_]+(?::[^}]*)?\}")]
    private static partial Regex TokenPattern();

    public PanelLooks Looks { get; set; } = PanelLooks.From(new Config());

    public DisplayMap Map => map;

    public static bool IsSeparatorText(string text)
    {
        var t = text.Trim();
        return t.Length >= 3 && t.All(c => c is '-' or '—' or '─' or '_');
    }

    // ---------------------------------------------------------------- config → document

    /// <summary>Fills <paramref name="doc"/> with <paramref name="lines"/>.</summary>
    public void Write(RichEditTextDocument doc, IList<Line> lines)
    {
        doc.SetText(TextSetOptions.None, "");
        int pos = 0;
        for (int i = 0; i < lines.Count; i++)
        {
            var line = lines[i];
            int start = pos;
            var (label, value) = LineLooks(line.Style);
            if (line.IsSeparator)
            {
                Append(doc, ref pos, SeparatorText, Looks.Label);
            }
            else if (!line.IsSpacer)
            {
                if (line.Label.Length > 0)
                {
                    WriteMarkup(doc, ref pos, line.Label, label);
                    Append(doc, ref pos, "\t", value);
                }
                WriteMarkup(doc, ref pos, line.Value, value);
            }
            if (i < lines.Count - 1) Append(doc, ref pos, "\r", value);
            SetParagraph(doc.GetRange(start, start), line.Style);
        }
        doc.Selection.SetRange(0, 0);
        doc.ClearUndoRedoHistory();
    }

    /// <summary>Fills a one-paragraph document (the title).</summary>
    public void WriteTitle(RichEditTextDocument doc, string title)
    {
        doc.SetText(TextSetOptions.None, "");
        int pos = 0;
        WriteMarkup(doc, ref pos, title, Looks.Title);
        doc.Selection.SetRange(0, 0);
        doc.ClearUndoRedoHistory();
    }

    /// <summary>
    /// The look of a line's label and value, with an old-style per-line style folded in
    /// (configs from before spans set bold/colour/font for the whole line).
    /// </summary>
    private (TextLook Label, TextLook Value) LineLooks(LineStyle? s)
    {
        if (s is null) return (Looks.Label, Looks.Value);
        TextLook Apply(TextLook l) => l with
        {
            Font = s.Font ?? l.Font,
            Size = s.FontSize ?? l.Size,
            Italic = s.Italic ?? l.Italic,
            Underline = s.Underline ?? l.Underline,
        };
        var label = Apply(Looks.Label) with { Color = ColorText.Parse(s.LabelColor, Looks.Label.Color) };
        var value = Apply(Looks.Value) with
        {
            Bold = s.Bold ?? Looks.Value.Bold,
            Color = ColorText.Parse(s.Color, Looks.Value.Color),
        };
        return (label, value);
    }

    private static void SetParagraph(ITextRange at, LineStyle? style)
    {
        at.Expand(TextRangeUnit.Paragraph);
        var p = at.ParagraphFormat;
        p.ListType = style?.Bullet == true ? MarkerType.Bullet : MarkerType.None;
        p.Alignment = style?.Align?.ToLowerInvariant() switch
        {
            "center" => ParagraphAlignment.Center,
            "right" => ParagraphAlignment.Right,
            _ => ParagraphAlignment.Left,
        };
        at.ParagraphFormat = p;
    }

    private void WriteMarkup(RichEditTextDocument doc, ref int pos, string markup, TextLook baseLook)
    {
        var stack = new Stack<TextLook>();
        stack.Push(baseLook);
        foreach (var piece in Markup.Parse(markup))
        {
            switch (piece)
            {
                case Markup.TextPiece t:
                    Append(doc, ref pos, t.Text, stack.Peek());
                    break;
                case Markup.PicturePiece p:
                    InsertPicture(doc.GetRange(pos, pos), p.Picture);
                    pos++;
                    break;
                case Markup.StyleStart s:
                    stack.Push(stack.Peek().With(s.Style));
                    break;
                case Markup.StyleEnd when stack.Count > 1:
                    stack.Pop();
                    break;
            }
        }
    }

    private void Append(RichEditTextDocument doc, ref int pos, string text, TextLook look)
    {
        if (text.Length == 0) return;
        var range = doc.GetRange(pos, pos);
        range.SetText(TextSetOptions.None, text);
        range.SetRange(pos, pos + text.Length);
        Apply(range, look);
        pos += text.Length;
    }

    /// <summary>Gives <paramref name="range"/> a look, remembering how the editor shows it.</summary>
    public void Apply(ITextRange range, TextLook look)
    {
        var f = range.CharacterFormat;
        f.Name = look.Font;
        f.Size = (float)look.Size;
        f.Bold = look.Bold ? FormatEffect.On : FormatEffect.Off;
        f.Italic = look.Italic ? FormatEffect.On : FormatEffect.Off;
        f.Underline = look.Underline ? UnderlineType.Single : UnderlineType.None;
        f.ForegroundColor = map.Show(look.Color);
        range.CharacterFormat = f;
        map.RecordFont(look.Font, range.CharacterFormat.Name);
    }

    /// <summary>Puts a picture at <paramref name="at"/>; its alt text is its token, which is how it's read back.</summary>
    public void InsertPicture(ITextRange at, PictureRef picture)
    {
        var (stream, width, height) = pictures.Open(picture);
        at.InsertImage(width, height, height, VerticalCharacterAlignment.Baseline, picture.ToToken(), stream);
    }

    // ---------------------------------------------------------------- document → config

    /// <summary>A run of text with one look. Pictures appear as their token.</summary>
    private sealed record Run(string Text, TextLook Look);

    private sealed record Paragraph(List<Run> Runs, bool Bullet, ParagraphAlignment Align)
    {
        public string Text => string.Concat(Runs.Select(r => r.Text));
    }

    /// <summary>Reads the lines back. <paramref name="maxValues"/> gives each value's "show at most" setting.</summary>
    public List<Line> Read(RichEditTextDocument doc, IReadOnlyDictionary<string, int> maxValues)
    {
        var paragraphs = Paragraphs(doc);
        // The document always ends with an empty paragraph mark; it isn't a line.
        if (paragraphs.Count > 0 && paragraphs[^1].Text.Length == 0) paragraphs.RemoveAt(paragraphs.Count - 1);

        var lines = new List<Line>();
        foreach (var p in paragraphs)
        {
            string text = p.Text;
            var line = new Line();
            if (text.Length == 0)
            {
                line.Kind = "Spacer";
            }
            else if (IsSeparatorText(text))
            {
                line.Kind = "Separator";
            }
            else
            {
                var (labelRuns, valueRuns) = SplitAtTab(p.Runs);
                line.Label = Encode(labelRuns, Looks.Label, Looks.Value).Trim();
                line.Value = Encode(valueRuns, Looks.Value, Looks.Label);
                line.MaxValues = maxValues.GetValueOrDefault(line.Value);
            }
            var style = new LineStyle
            {
                Bullet = p.Bullet && line.Kind is null ? true : null,
                Align = p.Align switch
                {
                    ParagraphAlignment.Center => "Center",
                    ParagraphAlignment.Right => "Right",
                    _ => null,
                },
            };
            line.Style = style.IsEmpty ? null : style;
            lines.Add(line);
        }
        return lines;
    }

    public string ReadTitle(RichEditTextDocument doc) =>
        string.Join(" ", Paragraphs(doc).Select(p => Encode(p.Runs, Looks.Title, null)).Where(t => t.Length > 0));

    /// <summary>The markup for the value of the paragraph holding <paramref name="position"/>.</summary>
    public string ValueAt(RichEditTextDocument doc, int position)
    {
        var range = doc.GetRange(position, position);
        range.Expand(TextRangeUnit.Paragraph);
        var runs = RunsIn(doc, range.StartPosition, range.EndPosition);
        return Encode(SplitAtTab(runs).Value, Looks.Value, Looks.Label);
    }

    private static (List<Run> Label, List<Run> Value) SplitAtTab(List<Run> runs)
    {
        var label = new List<Run>();
        var value = new List<Run>();
        bool seenTab = !runs.Any(r => r.Text.Contains('\t'));
        foreach (var r in runs)
        {
            if (seenTab) { value.Add(r); continue; }
            int tab = r.Text.IndexOf('\t');
            if (tab < 0) { label.Add(r); continue; }
            label.Add(r with { Text = r.Text[..tab] });
            value.Add(r with { Text = r.Text[(tab + 1)..] });
            seenTab = true;
        }
        return (label, value);
    }

    /// <summary>
    /// Runs as markup: text as written, with a span wherever the look differs from
    /// <paramref name="baseLook"/>. A field is never split: it takes the look of its first character.
    /// Text that looks exactly like the other part's default (<paramref name="inherited"/>) is taken as
    /// unformatted: it's what the editor gives new text typed after a value (Enter) or a label (Tab).
    /// </summary>
    private static string Encode(List<Run> runs, TextLook baseLook, TextLook? inherited)
    {
        string text = string.Concat(runs.Select(r => r.Text));
        var looks = new TextLook[text.Length];
        int at = 0;
        foreach (var r in runs)
        {
            for (int i = 0; i < r.Text.Length; i++) looks[at + i] = r.Look;
            at += r.Text.Length;
        }
        if (inherited is not null && inherited != baseLook)
        {
            for (int i = 0; i < looks.Length; i++) if (looks[i] == inherited) looks[i] = baseLook;
        }
        foreach (Match m in TokenPattern().Matches(text))
        {
            for (int i = m.Index + 1; i < m.Index + m.Length; i++) looks[i] = looks[m.Index];
        }

        var sb = new StringBuilder();
        SpanStyle? open = null;
        for (int i = 0; i < text.Length; i++)
        {
            var style = looks[i].DiffFrom(baseLook);
            if (style != open)
            {
                if (open is { IsEmpty: false }) sb.Append("{/style}");
                if (!style.IsEmpty) sb.Append(style.ToToken());
                open = style;
            }
            sb.Append(text[i]);
        }
        if (open is { IsEmpty: false }) sb.Append("{/style}");
        return sb.ToString();
    }

    private List<Paragraph> Paragraphs(RichEditTextDocument doc)
    {
        var story = doc.GetRange(0, 0);
        story.Expand(TextRangeUnit.Story);
        int end = story.EndPosition;
        var list = new List<Paragraph>();
        int pos = 0;
        while (pos < end)
        {
            var para = doc.GetRange(pos, pos);
            para.Expand(TextRangeUnit.Paragraph);
            int paraEnd = Math.Max(para.EndPosition, pos + 1);
            var format = para.ParagraphFormat;
            list.Add(new Paragraph(RunsIn(doc, pos, paraEnd), format.ListType == MarkerType.Bullet, format.Alignment));
            pos = paraEnd;
        }
        return list;
    }

    private List<Run> RunsIn(RichEditTextDocument doc, int start, int end)
    {
        var runs = new List<Run>();
        int p = start;
        while (p < end)
        {
            var run = doc.GetRange(p, p);
            run.Expand(TextRangeUnit.CharacterFormat);
            int runEnd = Math.Min(run.EndPosition, end);
            if (runEnd <= p) runEnd = p + 1;
            run.SetRange(p, runEnd);
            // Object text: a picture comes back as its alt text, which is its token.
            run.GetText(TextGetOptions.UseObjectText, out var text);
            text = text.Replace("\r", "").Replace("\n", "").Replace('\v', ' ');
            if (text.Length > 0) runs.Add(new Run(text, LookOf(run.CharacterFormat)));
            p = runEnd;
        }
        return runs;
    }

    /// <summary>The look of formatted text, in config terms (see <see cref="DisplayMap"/>).</summary>
    public TextLook LookOf(ITextCharacterFormat f) => new(
        map.RealFont(f.Name),
        f.Size,
        f.Bold == FormatEffect.On,
        f.Italic == FormatEffect.On,
        f.Underline is not (UnderlineType.None or UnderlineType.Undefined),
        map.Real(f.ForegroundColor));
}
