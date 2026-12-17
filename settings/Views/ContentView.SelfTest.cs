#if DEBUG
using DeskInfoSettings.Editor;
using DeskInfoSettings.Services;
using DeskInfoSettings.Text;
using Microsoft.UI.Text;

namespace DeskInfoSettings.Views;

/// <summary>
/// Debug builds only: <c>DESKINFO_SELFTEST=1</c> drives the real editor through its API (no
/// keyboard needed) and writes PASS/FAIL lines to the log. Checks that loading and reading back
/// changes nothing, and that formatting, bullets, fields and pictures end up in the config.
/// </summary>
public sealed partial class ContentView
{
    public async Task<bool> SelfTestAsync(string? picturePath)
    {
        bool ok = true;
        void Check(string name, bool pass, string detail = "")
        {
            ok &= pass;
            Log.Info($"SELFTEST {(pass ? "PASS" : "FAIL")} {name} {detail}");
        }

        while (!_loaded) await Task.Delay(100);
        var c = _vm.Config;
        await LoadAsync();
        // Baseline from the file: the in-memory config may already have been committed by a preview.
        var onDisk = Models.Config.FromJson(await File.ReadAllTextAsync(_vm.SavePath));
        var before = onDisk.Lines.Select(l => (l.Label, l.Value, l.Kind ?? "", l.MaxValues, l.Style?.Bullet, l.Style?.Align)).ToList();
        string title = onDisk.Title;
        Commit();
        var after = c.Lines.Select(l => (l.Label, l.Value, l.Kind ?? "", l.MaxValues, l.Style?.Bullet, l.Style?.Align)).ToList();
        var diffs = before.Zip(after).Where(p => p.First != p.Second).Select(p => $"[{p.First}] -> [{p.Second}]").ToList();
        Check("round trip keeps every line", before.Count == after.Count && diffs.Count == 0,
            $"{before.Count}->{after.Count} {string.Join("; ", diffs.Take(3))}");
        Check("round trip keeps the title", c.Title == title, $"'{title}' -> '{c.Title}'");

        // Bold the first label (up to the Tab).
        var doc = _lines.Document;
        doc.GetText(TextGetOptions.None, out var all);
        int tab = all.IndexOf('\t');
        var range = doc.GetRange(0, tab);
        var cf = range.CharacterFormat;
        cf.Bold = FormatEffect.On;
        range.CharacterFormat = cf;

        // A red, italic word inside the second value.
        var para = doc.GetRange(0, 0);
        para.Move(TextRangeUnit.Paragraph, 1);
        para.Expand(TextRangeUnit.Paragraph);
        para.GetText(TextGetOptions.None, out var second);
        int valueStart = para.StartPosition + second.IndexOf('\t') + 1;
        var word = doc.GetRange(valueStart, valueStart + 2);
        var wf = word.CharacterFormat;
        wf.Italic = FormatEffect.On;
        wf.ForegroundColor = Windows.UI.Color.FromArgb(255, 255, 0, 0);
        word.CharacterFormat = wf;

        // A new bulleted, centred line with a field, and a picture.
        var story = doc.GetRange(0, 0);
        story.Expand(TextRangeUnit.Story);
        int end = story.EndPosition - 1;
        var add = doc.GetRange(end, end);
        add.SetText(TextSetOptions.None, "\rTested\t{IPv4} ");
        int lineStart = end + 1;
        var newPara = doc.GetRange(lineStart, lineStart);
        newPara.Expand(TextRangeUnit.Paragraph);
        var pf = newPara.ParagraphFormat;
        pf.ListType = MarkerType.Bullet;
        pf.Alignment = ParagraphAlignment.Center;
        newPara.ParagraphFormat = pf;
        if (picturePath is not null && await _pictures.LoadAsync(picturePath))
        {
            int at = newPara.EndPosition - 1;
            _doc.InsertPicture(doc.GetRange(at, at), new PictureRef(picturePath, 40));
        }

        Commit();
        var first = c.Lines[0];
        Check("bold label becomes a span", first.Label.StartsWith("{style:b}", StringComparison.Ordinal) && first.Label.EndsWith("{/style}", StringComparison.Ordinal), first.Label);
        Check("value untouched by label bold", first.Value == before[0].Value, first.Value);
        var styled = c.Lines[1].Value;
        Check("formatting never splits a field", styled.StartsWith("{style:i|color=#FFFF0000}{OS}{/style}", StringComparison.Ordinal), styled);
        var last = c.Lines[^1];
        Check("new line label", last.Label == "Tested", last.Label);
        Check("new line value has the field", last.Value.StartsWith("{IPv4}", StringComparison.Ordinal), last.Value);
        Check("bullet saved", last.Style?.Bullet == true);
        Check("centre saved", last.Style?.Align == "Center");
        if (picturePath is not null)
            Check("picture saved with its width", last.Value.Contains($"{{picture:{picturePath}|width=40}}", StringComparison.Ordinal), last.Value);
        Check("no panel defaults leaked into spans", !c.Lines.Any(l => (l.Label + l.Value).Contains("font=", StringComparison.Ordinal) || (l.Label + l.Value).Contains("size=", StringComparison.Ordinal)));

        // Reload from the config (what happens after the panel font changes) and read again: stable.
        var saved = c.Lines.Select(l => (l.Label, l.Value)).ToList();
        await LoadAsync();
        Commit();
        var again = c.Lines.Select(l => (l.Label, l.Value)).ToList();
        Check("reload is stable", saved.SequenceEqual(again),
            string.Join("; ", saved.Zip(again).Where(p => p.First != p.Second).Take(3).Select(p => $"[{p.First}] -> [{p.Second}]")));

        // Panel font change: unformatted text follows; formatting stays.
        c.FontSize = 13;
        await LoadAsync();
        Commit();
        Check("panel size change adds no spans", !c.Lines.Any(l => (l.Label + l.Value).Contains("size=", StringComparison.Ordinal)));
        Check("bold survives a panel change", c.Lines[0].Label.StartsWith("{style:b}", StringComparison.Ordinal), c.Lines[0].Label);
        return ok;
    }
}
#endif
