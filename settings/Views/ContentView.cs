using System.ComponentModel;
using DeskInfoSettings.Editor;
using DeskInfoSettings.Models;
using DeskInfoSettings.Services;
using DeskInfoSettings.Text;
using DeskInfoSettings.ViewModels;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;
using Windows.UI;
using static DeskInfoSettings.Views.Ui;

namespace DeskInfoSettings.Views;

/// <summary>
/// The Content page: a BgInfo-style editor. The text sits on a surface coloured like the desktop
/// panel, formatted the way it will be drawn, with a toolbar for fonts, sizes, colours, bold,
/// italic, underline, bullets, alignment, fields and pictures.
/// </summary>
/// <remarks>
/// The editor keeps its own document; <see cref="LineDocument"/> converts it to and from the
/// config. The view model calls <see cref="Commit"/> (through <c>CommitContent</c>) whenever it
/// needs the lines, so the config is never behind what's on screen.
/// </remarks>
public sealed partial class ContentView : UserControl
{
    private static readonly Color DesktopBehindPanel = Color.FromArgb(255, 32, 36, 44);

    private readonly MainViewModel _vm;
    private readonly PictureStore _pictures = new();
    private readonly RichEditBox _title;
    private readonly RichEditBox _lines;
    private readonly Border _surface;
    private readonly SolidColorBrush _surfaceBrush = new(DesktopBehindPanel);
    private readonly StackPanel _options = new() { Spacing = 4 };
    private Dictionary<string, int> _maxValues = new();
    private readonly DisplayMap _map = new();
    private readonly LineDocument _doc;
    private PanelLooks _looks => _doc.Looks;
    private Config? _config;
    private RichEditBox _active;
    private bool _loading;
    private bool _loaded;
    /// <summary>The panel's defaults changed since the document was written: it must be rewritten before use.</summary>
    private bool _stale;
    /// <summary>The editors reported a change that <see cref="HandleEdits"/> hasn't looked at yet.</summary>
    private bool _editPending;
    /// <summary>The config as JSON when the editors were last read, to tell real edits from noise.</summary>
    private string? _committed;

    // Toolbar controls that follow the selection.
    private readonly ComboBox _font = new() { IsEditable = true, Width = 190 };
    private readonly NumberBox _size = new() { Width = 96, Minimum = 4, Maximum = 144, SmallChange = 1, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Compact };
    private readonly AppBarToggleButton _bold = Toggle("", "Bold (Ctrl+B)", "Bold");
    private readonly AppBarToggleButton _italic = Toggle("", "Italic (Ctrl+I)", "Italic");
    private readonly AppBarToggleButton _underline = Toggle("", "Underline (Ctrl+U)", "Underline");
    private readonly AppBarToggleButton _bullet = Toggle("", "Bullets", "Bullets");
    private readonly AppBarToggleButton _alignLeft = Toggle("", "Align left", "AlignLeft");
    private readonly AppBarToggleButton _alignCenter = Toggle("", "Center", "AlignCenter");
    private readonly AppBarToggleButton _alignRight = Toggle("", "Align right", "AlignRight");
    private bool _syncing;

    public ContentView(MainViewModel vm)
    {
        _vm = vm;
        _doc = new LineDocument(_pictures, _map) { Looks = PanelLooks.From(vm.Config) };
        _title = Editor("Title — for example {ComputerName}", "TitleEditor", singleLine: true);
        _lines = Editor("Type a label, press Tab, then insert a field…", "LinesEditor", singleLine: false);
        _lines.MinHeight = 320;
        _active = _lines;

        var stack = new StackPanel { Spacing = 0 };
        stack.Children.Add(_title);
        stack.Children.Add(new Border { Height = 1, Margin = new Thickness(0, 6, 0, 10), Background = new SolidColorBrush(Color.FromArgb(48, 255, 255, 255)) });
        stack.Children.Add(_lines);
        _surface = new Border
        {
            Background = _surfaceBrush,
            Child = stack,
            RequestedTheme = ElementTheme.Dark,
            Margin = new Thickness(12, 0, 12, 12),
        };

        var toolbar = Toolbar();
        var card = new Grid
        {
            Background = (Brush)Application.Current.Resources["CardBackgroundFillColorDefaultBrush"],
            BorderBrush = (Brush)Application.Current.Resources["CardStrokeColorDefaultBrush"],
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
        };
        card.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        card.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        Grid.SetRow(_surface, 1);
        card.Children.Add(toolbar);
        card.Children.Add(_surface);

        var help = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap,
            Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
            Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
            Margin = new Thickness(2, 8, 2, 0),
            Text = "Each line here is a line on the desktop: a label, Tab, then its value (Ctrl+Tab leaves the editor). Leave a line empty for a gap, "
                 + "or type --- for a dividing line. {Fields} such as {IPv4} are filled in when the info is drawn. "
                 + "Select text to change how it looks; Ctrl+B, Ctrl+I and Ctrl+U work too.",
        };

        Content = Page(Section("Text on the desktop"), card, help, Section("Options"), _options);

        vm.CommitContent = Commit;
        vm.ConfigReplaced += () => LoadAsync().Forget("Loading the editor", ShowError);
    }

    /// <summary>Call when the page is shown: redraws the text if the panel's look changed meanwhile.</summary>
    public void OnShown()
    {
        if (_stale) LoadAsync().Forget("Loading the editor", ShowError);
    }

    private void ShowError(Exception e) =>
        _vm.SetStatus("Something went wrong in the editor", e.Message + " (details are in the log)", InfoBarSeverity.Error);

    // ------------------------------------------------------------ loading and saving

    private async Task LoadAsync()
    {
        var c = _vm.Config;
        _pictures.ProfileDir = _vm.ProfileDir;
        // A list, not a lazy query: the editors may be read into the config (Commit) while this
        // waits, which rewrites c.Lines when c is the profile already shown.
        string[] texts = [.. c.Lines.SelectMany(l => new[] { l.Label, l.Value }), c.Title];
        await _pictures.LoadAsync(texts);
        if (!ReferenceEquals(c, _vm.Config)) return; // another profile was opened meanwhile

        // Only now, with the document about to be rewritten: until here a Commit must still go
        // to the profile the editors show, not the one being opened.
        if (_config is not null) _config.PropertyChanged -= OnConfigChanged;
        _config = c;
        c.PropertyChanged += OnConfigChanged;
        _doc.Looks = PanelLooks.From(c);
        _loading = true;
        try
        {
            _map.Surface = Composite(ColorText.Parse(c.PanelColor, Color.FromArgb(115, 0, 0, 0)), DesktopBehindPanel);
            _surfaceBrush.Color = _map.Surface;
            _surface.Padding = new Thickness(Math.Clamp(c.PanelPadding, 8, 40));
            _surface.CornerRadius = new CornerRadius(Math.Clamp(c.PanelCornerRadius, 0, 24));
            _doc.WriteTitle(_title.Document, c.Title);
            SetAlignment(_title.Document, c.TitleAlign);
            _doc.Write(_lines.Document, c.Lines);
            _tabStop = 0;
            _maxValues = c.Lines.Where(l => l.MaxValues > 0)
                .GroupBy(l => l.Value).ToDictionary(g => g.Key, g => g.First().MaxValues);
            BuildOptions(c);
            if (_font.Items.Count != _vm.Fonts.Count)
            {
                _font.Items.Clear();
                foreach (var name in _vm.Fonts) _font.Items.Add(name);
            }
            _stale = false;
            _loaded = true;
        }
        finally
        {
            _loading = false;
        }
        // What the editors hold now is the profile as opened: later reads are compared to this.
        Commit();
        _committed = c.ToJson();
        EditorChanged();
        SyncToolbar();
    }

    /// <summary>
    /// Called for every TextChanged. A RichEditBox raises one for each text or formatting step,
    /// and only after the code that made the steps has returned: writing a profile into the
    /// editors raises about 500, which arrive after <see cref="_loading"/> is off again. Reading
    /// the editors back is the expensive part (about 1 MB of objects each time), so the events
    /// are only noted here and <see cref="HandleEdits"/> runs once, when they have all arrived.
    /// </summary>
    private void EditorChanged()
    {
        if (_loading || _editPending) return;
        _editPending = true;
        // Low priority: after the events already queued, and after input and layout.
        DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low, HandleEdits);
    }

    /// <summary>
    /// Lines the values up again and reads the editors into the config. Only a change to the
    /// config counts as an edit (title mark, preview): loading, lining up and moving the caret
    /// also raise TextChanged, and those leave the config as it was.
    /// </summary>
    private void HandleEdits()
    {
        _editPending = false;
        if (!_loaded || _stale || _loading || _config is null) return;
        AlignValues();
        Commit();
        string json = _config.ToJson();
        if (json == _committed) return;
        _committed = json;
        _vm.Changed();
    }

    private void OnConfigChanged(object? sender, PropertyChangedEventArgs e)
    {
        // These change what "unformatted" text looks like, so the document must be redrawn
        // before it's read again (otherwise the old defaults would be saved as formatting).
        if (e.PropertyName is nameof(Config.Font) or nameof(Config.FontSize) or nameof(Config.TitleFontSize)
            or nameof(Config.LabelColor) or nameof(Config.ValueColor) or nameof(Config.TitleColor)
            or nameof(Config.ValueBold) or nameof(Config.PanelColor) or nameof(Config.PanelPadding)
            or nameof(Config.PanelCornerRadius))
        {
            _stale = true;
        }
    }

    /// <summary>Copies the editor's text into the config.</summary>
    public void Commit()
    {
        if (!_loaded || _stale || _loading || _config is null) return;
        _config.Title = _doc.ReadTitle(_title.Document);
        _config.TitleAlign = AlignmentOf(_title.Document);
        var lines = _doc.Read(_lines.Document, _maxValues);
        _config.Lines.Clear();
        foreach (var l in lines) _config.Lines.Add(l);
    }

    private void BuildOptions(Config c)
    {
        _options.Children.Clear();
        _options.Children.Add(Card("", "Hide lines whose fields are all empty", "For example a Gateway line on a PC with no gateway.",
            Ui.Toggle(c.HideEmptyLines, v => c.HideEmptyLines = v, _vm.Changed), "HideEmptyLines"));
        _options.Children.Add(Card("", "Ignore virtual network adapters", "Hyper-V, VPN, WSL and similar adapters are left out of network fields.",
            Ui.Toggle(c.HideVirtualAdapters, v => c.HideVirtualAdapters = v, _vm.Changed), "HideVirtualAdapters"));
    }

    // ------------------------------------------------------------ the editors

    private RichEditBox Editor(string placeholder, string id, bool singleLine)
    {
        var box = new RichEditBox
        {
            PlaceholderText = placeholder,
            AcceptsReturn = !singleLine,
            TextWrapping = singleLine ? TextWrapping.NoWrap : TextWrapping.Wrap,
            BorderThickness = new Thickness(0),
            Padding = new Thickness(0),
            ClipboardCopyFormat = RichEditClipboardFormat.AllFormats,
            IsSpellCheckEnabled = false,
            IsTextPredictionEnabled = false,
        };
        // The editor is drawn on the panel colour, like the desktop: no field chrome of its own.
        foreach (var key in new[]
        {
            "TextControlBackground", "TextControlBackgroundPointerOver", "TextControlBackgroundFocused",
            "TextControlBackgroundDisabled", "TextControlBorderBrush", "TextControlBorderBrushPointerOver",
            "TextControlBorderBrushFocused",
        })
        {
            box.Resources[key] = new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        }
        box.Resources["TextControlPlaceholderForeground"] = new SolidColorBrush(Color.FromArgb(140, 255, 255, 255));
        box.Resources["TextControlPlaceholderForegroundFocused"] = new SolidColorBrush(Color.FromArgb(140, 255, 255, 255));
        AutomationProperties.SetAutomationId(box, id);
        AutomationProperties.SetName(box, singleLine ? "Title" : "Lines");

        box.GotFocus += (_, _) => { _active = box; SyncToolbar(); };
        box.SelectionChanged += (_, _) => SyncToolbar();
        box.TextChanged += (_, _) => EditorChanged();
        box.Paste += OnPaste;
        if (!singleLine) box.PreviewKeyDown += OnLinesKeyDown;
        return box;
    }

    /// <summary>
    /// Tab separates a label from its value, so it types a tab here (a RichEditBox would move
    /// focus instead); Shift+Tab and Ctrl+Tab still move focus, so the keyboard isn't trapped.
    /// After Enter the new line starts as a label, after Tab as a value: without this, new text
    /// takes the look of the character before it (a value's bold, a label's grey).
    /// </summary>
    private void OnLinesKeyDown(object sender, Microsoft.UI.Xaml.Input.KeyRoutedEventArgs e)
    {
        var modifiers = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(Windows.System.VirtualKey.Shift)
                        | Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(Windows.System.VirtualKey.Control);
        bool plain = !modifiers.HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        var selection = _lines.Document.Selection;
        if (e.Key == Windows.System.VirtualKey.Tab && plain)
        {
            e.Handled = true;
            selection.TypeText("\t");
            _doc.Apply(selection, _looks.Value);
        }
        else if (e.Key == Windows.System.VirtualKey.Enter)
        {
            DispatcherQueue.TryEnqueue(() =>
            {
                if (selection.Length == 0) _doc.Apply(selection, _looks.Label);
            });
        }
    }
    private void OnPaste(object sender, TextControlPasteEventArgs e)
    {
        var content = Clipboard.GetContent();
        if (content.Contains(StandardDataFormats.Bitmap) && !content.Contains(StandardDataFormats.Text))
        {
            // A pasted picture has no file behind it, so it couldn't be saved with the profile.
            e.Handled = true;
            _vm.SetStatus("Pictures can't be pasted", "Save the picture as a file, then use Insert picture.", InfoBarSeverity.Informational);
        }
    }

    private ITextSelection Selection => _active.Document.Selection;

    private bool TitleActive => ReferenceEquals(_active, _title);

    // ------------------------------------------------------------ toolbar

    private CommandBar Toolbar()
    {
        var bar = new CommandBar
        {
            DefaultLabelPosition = CommandBarDefaultLabelPosition.Collapsed,
            HorizontalAlignment = HorizontalAlignment.Left,
            IsDynamicOverflowEnabled = true,
            OverflowButtonVisibility = CommandBarOverflowButtonVisibility.Auto,
            Margin = new Thickness(4, 4, 4, 4),
        };
        AutomationProperties.SetAutomationId(bar, "FormatToolbar");

        AutomationProperties.SetName(_font, "Font");
        AutomationProperties.SetAutomationId(_font, "SelectionFont");
        ToolTipService.SetToolTip(_font, "Font");
        _font.SelectionChanged += (_, _) => { if (!_syncing && _font.SelectedItem is string f) SetFont(f); };
        _font.TextSubmitted += (_, e) => { if (!string.IsNullOrWhiteSpace(e.Text)) SetFont(e.Text.Trim()); };

        AutomationProperties.SetName(_size, "Size");
        AutomationProperties.SetAutomationId(_size, "SelectionSize");
        ToolTipService.SetToolTip(_size, "Size (pt)");
        _size.ValueChanged += (_, e) =>
        {
            if (!_syncing && !double.IsNaN(e.NewValue)) Format(cf => cf.Size = (float)e.NewValue, refocus: false);
        };

        _bold.Click += (_, _) => Format(cf => cf.Bold = _bold.IsChecked == true ? FormatEffect.On : FormatEffect.Off);
        _italic.Click += (_, _) => Format(cf => cf.Italic = _italic.IsChecked == true ? FormatEffect.On : FormatEffect.Off);
        _underline.Click += (_, _) => Format(cf => cf.Underline = _underline.IsChecked == true ? UnderlineType.Single : UnderlineType.None);
        _bullet.Click += (_, _) => Paragraph(p => p.ListType = _bullet.IsChecked == true ? MarkerType.Bullet : MarkerType.None);
        _alignLeft.Click += (_, _) => Paragraph(p => p.Alignment = ParagraphAlignment.Left);
        _alignCenter.Click += (_, _) => Paragraph(p => p.Alignment = ParagraphAlignment.Center);
        _alignRight.Click += (_, _) => Paragraph(p => p.Alignment = ParagraphAlignment.Right);

        bar.PrimaryCommands.Add(new AppBarElementContainer { Content = _font, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 6, 0) });
        bar.PrimaryCommands.Add(new AppBarElementContainer { Content = _size, VerticalAlignment = VerticalAlignment.Center });
        bar.PrimaryCommands.Add(new AppBarSeparator());
        bar.PrimaryCommands.Add(_bold);
        bar.PrimaryCommands.Add(_italic);
        bar.PrimaryCommands.Add(_underline);
        bar.PrimaryCommands.Add(ColorCommand());
        bar.PrimaryCommands.Add(new AppBarSeparator());
        bar.PrimaryCommands.Add(_bullet);
        bar.PrimaryCommands.Add(_alignLeft);
        bar.PrimaryCommands.Add(_alignCenter);
        bar.PrimaryCommands.Add(_alignRight);
        bar.PrimaryCommands.Add(new AppBarSeparator());
        bar.PrimaryCommands.Add(FieldCommand());
        bar.PrimaryCommands.Add(PictureCommand());
        bar.PrimaryCommands.Add(PictureSizeCommand());
        bar.PrimaryCommands.Add(Command("", "Add a dividing line", "InsertSeparator", InsertSeparator));

        bar.SecondaryCommands.Add(MaxValuesCommand());
        bar.SecondaryCommands.Add(Command("", "Clear formatting", "ClearFormatting", ClearFormatting));
        return bar;
    }

    private static AppBarToggleButton Toggle(string glyph, string label, string id)
    {
        var b = new AppBarToggleButton { Icon = new FontIcon { Glyph = glyph }, Label = label };
        ToolTipService.SetToolTip(b, label);
        AutomationProperties.SetAutomationId(b, id);
        return b;
    }

    private static AppBarButton Command(string glyph, string label, string id, Action click)
    {
        var b = new AppBarButton { Icon = new FontIcon { Glyph = glyph }, Label = label };
        ToolTipService.SetToolTip(b, label);
        AutomationProperties.SetAutomationId(b, id);
        b.Click += (_, _) => click();
        return b;
    }

    /// <summary>Updates the toolbar to show the selection's formatting.</summary>
    private void SyncToolbar()
    {
        if (_loading) return;
        _syncing = true;
        try
        {
            var cf = Selection.CharacterFormat;
            var pf = Selection.ParagraphFormat;
            _bold.IsChecked = cf.Bold == FormatEffect.On;
            _italic.IsChecked = cf.Italic == FormatEffect.On;
            _underline.IsChecked = cf.Underline is not (UnderlineType.None or UnderlineType.Undefined);
            if (!string.IsNullOrEmpty(cf.Name)) { var name = _map.RealFont(cf.Name); _font.Text = name; _font.SelectedItem = _vm.Fonts.Contains(name) ? name : null; }
            if (cf.Size is > 0 and < 2000) _size.Value = Math.Round(cf.Size, 1);
            _bullet.IsChecked = pf.ListType == MarkerType.Bullet;
            _bullet.IsEnabled = !TitleActive;
            _alignLeft.IsChecked = pf.Alignment is ParagraphAlignment.Left or ParagraphAlignment.Undefined;
            _alignCenter.IsChecked = pf.Alignment == ParagraphAlignment.Center;
            _alignRight.IsChecked = pf.Alignment == ParagraphAlignment.Right;
        }
        finally
        {
            _syncing = false;
        }
    }

    private void Format(Action<ITextCharacterFormat> change, bool refocus = true)
    {
        var format = Selection.CharacterFormat;
        change(format);
        Selection.CharacterFormat = format;
        if (refocus) _active.Focus(FocusState.Programmatic);
        SyncToolbar();
    }

    private void SetFont(string name)
    {
        _map.RecordFont(name, name);
        Format(cf => cf.Name = name);
    }

    private void Paragraph(Action<ITextParagraphFormat> change)
    {
        var format = Selection.ParagraphFormat;
        change(format);
        Selection.ParagraphFormat = format;
        _active.Focus(FocusState.Programmatic);
        SyncToolbar();
    }

    private AppBarButton ColorCommand()
    {
        var picker = new ColorPicker { IsAlphaEnabled = false, IsMoreButtonVisible = false, IsHexInputVisible = true, Color = ColorText.White };
        var automatic = new Button { Content = "Automatic (the panel's color for this part)", HorizontalAlignment = HorizontalAlignment.Stretch };
        var panel = new StackPanel { Spacing = 12 };
        panel.Children.Add(picker);
        panel.Children.Add(automatic);
        var flyout = new Flyout { Content = panel };
        var button = new AppBarButton { Icon = new FontIcon { Glyph = "" }, Label = "Text color", Flyout = flyout };
        ToolTipService.SetToolTip(button, "Text color");
        AutomationProperties.SetAutomationId(button, "TextColor");
        flyout.Opening += (_, _) => picker.Color = Selection.CharacterFormat.ForegroundColor;
        picker.ColorChanged += (_, e) =>
        {
            if (flyout.IsOpen) Format(cf => cf.ForegroundColor = e.NewColor, refocus: false);
        };
        automatic.Click += (_, _) =>
        {
            ForEachPart((range, look) =>
            {
                var cf = range.CharacterFormat;
                cf.ForegroundColor = _map.Show(look.Color);
                range.CharacterFormat = cf;
            });
            flyout.Hide();
        };
        return button;
    }

    /// <summary>
    /// "Insert field": a search box over a list of every field the engine knows
    /// (<c>DeskInfo.exe --tokens --json</c>). The list is always shown, all of it until something
    /// is typed, then only the fields whose name or description match. Click a field, or press
    /// Enter, to insert it at the cursor.
    /// </summary>
    /// <remarks>
    /// This was an <see cref="AutoSuggestBox"/>, but its suggestion pop-up never opened inside the
    /// toolbar's flyout (a pop-up in a pop-up), so the list stayed empty. A plain list in the
    /// flyout has no such problem and shows every field without typing.
    /// </remarks>
    private AppBarButton FieldCommand()
    {
        var search = new TextBox { PlaceholderText = "Search fields: IP, disk, user, memory…" };
        AutomationProperties.SetAutomationId(search, "FieldSearch");
        AutomationProperties.SetName(search, "Search fields");
        var list = new ListView
        {
            SelectionMode = ListViewSelectionMode.Single,
            IsItemClickEnabled = true,
            MaxHeight = 380,
        };
        AutomationProperties.SetAutomationId(list, "FieldList");
        AutomationProperties.SetName(list, "Fields");
        var empty = new TextBlock { Margin = new Thickness(12, 8, 12, 8), TextWrapping = TextWrapping.Wrap, Visibility = Visibility.Collapsed };
        var panel = new StackPanel { Width = 440, Spacing = 8 };
        panel.Children.Add(search);
        panel.Children.Add(list);
        panel.Children.Add(empty);
        var flyout = new Flyout { Content = panel };
        var button = new AppBarButton { Icon = new FontIcon { Glyph = "\uE943" }, Label = "Insert field", Flyout = flyout };
        ToolTipService.SetToolTip(button, "Insert a field ({IPv4}, {Disks}…)");
        AutomationProperties.SetAutomationId(button, "InsertField");

        static ListViewItem Row(string token, string description)
        {
            var grid = new Grid { ColumnSpacing = 12 };
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(170) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            grid.Children.Add(new TextBlock { Text = token, FontFamily = new FontFamily("Consolas"), TextTrimming = TextTrimming.CharacterEllipsis, VerticalAlignment = VerticalAlignment.Center });
            var text = new TextBlock { Text = description, TextWrapping = TextWrapping.Wrap, Opacity = 0.75, VerticalAlignment = VerticalAlignment.Center };
            Grid.SetColumn(text, 1);
            grid.Children.Add(text);
            var item = new ListViewItem { Content = grid, Tag = token };
            AutomationProperties.SetName(item, $"{token}, {description}");
            return item;
        }
        void Show(string text)
        {
            list.Items.Clear();
            foreach (var (token, description) in _vm.Tokens.Where(t => text.Length == 0
                         || t.Token.Contains(text, StringComparison.OrdinalIgnoreCase)
                         || t.Description.Contains(text, StringComparison.OrdinalIgnoreCase)))
            {
                list.Items.Add(Row(token, description));
            }
            if (list.Items.Count > 0) list.SelectedIndex = 0;
            empty.Text = _vm.Tokens.Count == 0
                ? "The list of fields isn't loaded: DeskInfo.exe didn't answer. See the message at the bottom of the window, or the log."
                : $"No field matches \u201c{text}\u201d.";
            empty.Visibility = list.Items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            list.Visibility = list.Items.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        }
        void Insert(object? item)
        {
            if ((item as ListViewItem)?.Tag is not string token) return;
            flyout.Hide();
            Selection.TypeText(token);
            _active.Focus(FocusState.Programmatic);
        }

        flyout.Opened += (_, _) =>
        {
            search.Text = "";
            Show("");
            list.ScrollIntoView(list.Items.FirstOrDefault());
            search.Focus(FocusState.Programmatic);
        };
        search.TextChanged += (_, _) => Show(search.Text.Trim());
        search.KeyDown += (_, e) =>
        {
            switch (e.Key)
            {
                case Windows.System.VirtualKey.Enter:
                    Insert(list.SelectedItem);
                    e.Handled = true;
                    break;
                case Windows.System.VirtualKey.Down when list.Items.Count > 0:
                    list.SelectedIndex = Math.Min(list.SelectedIndex + 1, list.Items.Count - 1);
                    list.ScrollIntoView(list.SelectedItem);
                    e.Handled = true;
                    break;
                case Windows.System.VirtualKey.Up when list.Items.Count > 0:
                    list.SelectedIndex = Math.Max(list.SelectedIndex - 1, 0);
                    list.ScrollIntoView(list.SelectedItem);
                    e.Handled = true;
                    break;
            }
        };
        // ItemClick hands over the item's content (the Grid), not the ListViewItem: find its row.
        list.ItemClick += (_, e) => Insert(list.Items.OfType<ListViewItem>().FirstOrDefault(i => ReferenceEquals(i.Content, e.ClickedItem)) ?? e.ClickedItem);
        list.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter) { Insert(list.SelectedItem); e.Handled = true; }
        };
        return button;
    }

    private AppBarButton PictureCommand() => Command("", "Insert picture", "InsertPicture", async () =>
    {
        var target = _active;
        string? path = await Dialogs.OpenAsync("Insert a picture", Dialogs.ImageTypes);
        if (path is null) return;
        string stored = ProfileFiles.StoredPath(path, _vm.ProfileDir);
        if (!await _pictures.LoadAsync(stored))
        {
            _vm.SetStatus("Can't show this picture", $"{path} couldn't be read. WebP and HEIC need Windows' codecs for them (built into Windows 11).", InfoBarSeverity.Warning);
        }
        else if (Path.IsPathRooted(stored))
        {
            _vm.SetStatus("Tip", "Keep pictures in the same folder as the profile, so the two can be copied to another PC together. Saving copies imported pictures there.", InfoBarSeverity.Informational);
        }
        _active = target;
        var selection = Selection;
        _doc.InsertPicture(selection, new PictureRef(stored));
        selection.Collapse(false);
        _active.Focus(FocusState.Programmatic);
    });

    /// <summary>The picture the selection is on (start position and token), if any.</summary>
    private (int At, PictureRef Picture)? SelectedPicture()
    {
        var doc = _active.Document;
        int start = Selection.StartPosition, end = Selection.EndPosition;
        foreach (int at in end - start == 1 ? new[] { start } : new[] { start, start - 1 })
        {
            if (at < 0) continue;
            var range = doc.GetRange(at, at + 1);
            range.GetText(TextGetOptions.None, out var ch);
            if (ch != "￼") continue;
            range.GetText(TextGetOptions.UseObjectText, out var alt);
            if (Markup.Parse(alt).OfType<Markup.PicturePiece>().FirstOrDefault() is { } piece) return (at, piece.Picture);
        }
        return null;
    }

    private AppBarButton PictureSizeCommand()
    {
        var hint = new TextBlock { TextWrapping = TextWrapping.Wrap, MaxWidth = 280 };
        var width = new NumberBox
        {
            Header = "Width (px at 100%)",
            Minimum = 4,
            Maximum = 4000,
            SmallChange = 8,
            LargeChange = 32,
            SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline,
        };
        AutomationProperties.SetAutomationId(width, "PictureWidth");
        var original = new Button { Content = "Original size" };
        var transparent = new ToggleSwitch { Header = "See-through background (the top-left pixel's colour)" };
        AutomationProperties.SetAutomationId(transparent, "PictureTransparent");
        var panel = new StackPanel { Spacing = 10, Width = 280 };
        panel.Children.Add(hint);
        panel.Children.Add(width);
        panel.Children.Add(original);
        panel.Children.Add(transparent);
        var flyout = new Flyout { Content = panel };
        var button = new AppBarButton { Icon = new FontIcon { Glyph = "" }, Label = "Picture size", Flyout = flyout };
        ToolTipService.SetToolTip(button, "Resize the selected picture, or make its background see-through");
        AutomationProperties.SetAutomationId(button, "PictureSize");

        (int At, PictureRef Picture)? current = null;
        bool setting = false;
        flyout.Opening += (_, _) =>
        {
            current = SelectedPicture();
            bool has = current is not null;
            width.IsEnabled = original.IsEnabled = transparent.IsEnabled = has;
            hint.Text = has ? "Height follows the width." : "Click a picture in the text first, then come back here.";
            setting = true;
            var natural = has ? _pictures.SizeOf(current!.Value.Picture.Path) : null;
            width.Value = has ? (current!.Value.Picture.Width > 0 ? current.Value.Picture.Width : natural?.Width ?? 64) : double.NaN;
            transparent.IsOn = has && current!.Value.Picture.Transparent;
            setting = false;
        };
        void Resize(double w) => Replace(p => p with { Width = w });
        void Replace(Func<PictureRef, PictureRef> change)
        {
            if (current is not { } c || setting) return;
            var picture = change(c.Picture);
            var range = _active.Document.GetRange(c.At, c.At + 1);
            range.SetText(TextSetOptions.None, "");
            _doc.InsertPicture(range, picture);
            _active.Document.Selection.SetRange(c.At, c.At + 1);
            current = (c.At, picture);
        }
        transparent.Toggled += (_, _) => Replace(p => p with { Transparent = transparent.IsOn });
        width.ValueChanged +=(_, e) => { if (!double.IsNaN(e.NewValue)) Resize(Math.Round(e.NewValue)); };
        original.Click += (_, _) =>
        {
            Resize(0);
            setting = true;
            width.Value = current is { } c ? _pictures.SizeOf(c.Picture.Path)?.Width ?? 64 : double.NaN;
            setting = false;
        };
        return button;
    }

    private void InsertSeparator()
    {
        if (TitleActive) _active = _lines;
        var doc = _lines.Document;
        var paragraph = doc.GetRange(Selection.EndPosition, Selection.EndPosition);
        paragraph.Expand(TextRangeUnit.Paragraph);
        int end = Math.Max(paragraph.StartPosition, paragraph.EndPosition - 1);
        var range = doc.GetRange(end, end);
        range.SetText(TextSetOptions.None, "\r" + LineDocument.SeparatorText);
        range.SetRange(end + 1, end + 1 + LineDocument.SeparatorText.Length);
        _doc.Apply(range, _looks.Label);
        var pf = range.ParagraphFormat;
        pf.ListType = MarkerType.None;
        pf.Alignment = ParagraphAlignment.Left;
        range.ParagraphFormat = pf;
        doc.Selection.SetRange(range.EndPosition, range.EndPosition);
        _lines.Focus(FocusState.Programmatic);
    }

    private AppBarButton MaxValuesCommand()
    {
        var count = new NumberBox
        {
            Header = "Show at most this many values (0 = all)",
            Minimum = 0,
            Maximum = 99,
            SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Inline,
        };
        AutomationProperties.SetAutomationId(count, "MaxValues");
        var hint = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap,
            Text = "For fields with several values, like {IPv4} on a PC with several network adapters.",
        };
        var panel = new StackPanel { Spacing = 10, Width = 300, Children = { hint, count } };
        var flyout = new Flyout { Content = panel };
        var button = new AppBarButton { Icon = new FontIcon { Glyph = "" }, Label = "Values on this line…", Flyout = flyout };
        AutomationProperties.SetAutomationId(button, "ValuesOnLine");
        string key = "";
        flyout.Opening += (_, _) =>
        {
            key = TitleActive ? "" : _doc.ValueAt(_lines.Document, Selection.StartPosition);
            count.IsEnabled = key.Length > 0;
            count.Value = _maxValues.GetValueOrDefault(key);
        };
        count.ValueChanged += (_, e) =>
        {
            if (key.Length == 0 || double.IsNaN(e.NewValue)) return;
            _maxValues[key] = (int)e.NewValue;
            _vm.Changed();
        };
        return button;
    }

    private void ClearFormatting()
    {
        ForEachPart((range, look) => _doc.Apply(range, look));
        _active.Focus(FocusState.Programmatic);
    }

    /// <summary>
    /// Calls <paramref name="action"/> for each part of the selection with the look that part has
    /// when unformatted: the title's, or a label's or value's (split at each paragraph's Tab).
    /// </summary>
    private void ForEachPart(Action<ITextRange, TextLook> action)
    {
        var doc = _active.Document;
        int start = Selection.StartPosition, end = Selection.EndPosition;
        if (TitleActive)
        {
            action(doc.GetRange(start, end), _looks.Title);
            return;
        }
        int pos = start;
        do
        {
            var para = doc.GetRange(pos, pos);
            para.Expand(TextRangeUnit.Paragraph);
            para.GetText(TextGetOptions.None, out var text);
            int tab = text.IndexOf('\t');
            int split = tab >= 0 ? para.StartPosition + tab + 1 : para.StartPosition;
            int from = Math.Max(start, para.StartPosition), to = Math.Min(end, para.EndPosition);
            if (from < Math.Min(to, split)) action(doc.GetRange(from, Math.Min(to, split)), _looks.Label);
            if (Math.Max(from, split) < to) action(doc.GetRange(Math.Max(from, split), to), _looks.Value);
            if (para.EndPosition <= pos) break;
            pos = para.EndPosition;
        } while (pos < end);
    }

    // ------------------------------------------------------------ helpers

    private static void SetAlignment(RichEditTextDocument doc, string align)
    {
        var range = doc.GetRange(0, 0);
        range.Expand(TextRangeUnit.Story);
        var pf = range.ParagraphFormat;
        pf.Alignment = align.ToLowerInvariant() switch
        {
            "center" => ParagraphAlignment.Center,
            "right" => ParagraphAlignment.Right,
            _ => ParagraphAlignment.Left,
        };
        range.ParagraphFormat = pf;
    }

    private static string AlignmentOf(RichEditTextDocument doc) => doc.GetRange(0, 0).ParagraphFormat.Alignment switch
    {
        ParagraphAlignment.Center => "Center",
        ParagraphAlignment.Right => "Right",
        _ => "Left",
    };

    /// <summary>Where the values start, in points: the widest label plus a gap, like the panel's columns.</summary>
    /// <summary>
    /// Puts the values in one column, as the panel does: one tab stop just past the widest label.
    /// Labels are measured where the editor drew them, so bold, other fonts and bullets count.
    /// </summary>
    private float _tabStop;

    private void AlignValues()
    {
        var doc = _lines.Document;
        doc.GetText(TextGetOptions.UseObjectText, out string text);
        double origin = double.MaxValue, widest = 0;
        int start = 0;
        foreach (var para in text.Split('\r'))
        {
            int tab = para.IndexOf('\t');
            var lineStart = doc.GetRange(start, start);
            lineStart.GetRect(PointOptions.None, out var at, out _);
            if (at.Width > 0 || at.Height > 0) origin = Math.Min(origin, at.X);
            if (tab > 0)
            {
                var label = doc.GetRange(start + tab, start + tab);
                label.GetRect(PointOptions.None, out var end, out _);
                widest = Math.Max(widest, end.X);
            }
            start += para.Length + 1;
        }
        if (widest <= 0 || origin == double.MaxValue) return;
        double gapPixels = _looks.Value.Size * 96 / 72;
        float stop = (float)Math.Max(12, (widest - origin + gapPixels) * 72 / 96);
        if (Math.Abs(_tabStop - stop) < 0.5f) return;
        _tabStop = stop;
        // An explicit stop on every paragraph: changing DefaultTabStop doesn't re-lay out text
        // that's already there. New paragraphs copy it from the one Enter was pressed in.
        bool wasLoading = _loading;
        _loading = true;
        try
        {
            var all = doc.GetRange(0, int.MaxValue);
            all.ParagraphFormat.ClearAllTabs();
            all.ParagraphFormat.AddTab(stop, TabAlignment.Left, TabLeader.Spaces);
        }
        finally { _loading = wasLoading; }
    }
    private static Color Composite(Color top, Color bottom)
    {
        double a = top.A / 255.0;
        byte Mix(byte t, byte b) => (byte)Math.Round(t * a + b * (1 - a));
        return Color.FromArgb(255, Mix(top.R, bottom.R), Mix(top.G, bottom.G), Mix(top.B, bottom.B));
    }
}
