# 6. The settings window

`DeskInfo.exe --settings` opens a WinUI 3 window, using the same controls as Windows 11's
Settings app. It's written in C# (`settings/`) and published with **Native AOT**, which compiles
it ahead of time into native code that needs no .NET installed: `DeskInfo.dll`, which
`DeskInfo.exe` carries packed inside it and loads only when a window opens
([chapter 9](09-one-program.md) explains how). WinUI itself comes from the Windows App Runtime
that Windows 11 keeps installed, so DeskInfo stays one file. The engine stays in Rust; the window only edits `config.json` and runs the engine to preview and
apply it.

## The shape of it

```mermaid
flowchart LR
    W["MainWindow<br/>navigation, file commands, preview"] --> VM["MainViewModel<br/>the config, status, saving"]
    W --> P["Pages<br/>Content, Appearance, Layout,<br/>Background, Behavior"]
    P -- "change a setting" --> VM
    VM -- "IEngine" --> E["DeskInfo.exe<br/>--preview, --fonts, --tokens,<br/>--import-bgi, --apply"]
```

- **`MainViewModel`** holds the open profile (`Config`), its path, the status bar and the busy
  flag. Its properties come from CommunityToolkit.Mvvm's `[ObservableProperty]`, so the window's
  `x:Bind` bindings update by themselves, like a Java property-change listener written for you.
- **The pages** build their controls in C# (`Views/SettingsPages.cs`) using the small factory in
  `Views/Ui.cs`: `Card`, `Toggle`, `Number`, `Choice`, `ColorButton` and so on. Each one shows a
  value from the config and writes it back when it changes, then calls `vm.Changed()`.
- **`IEngine`** (`Services/Engine.cs`) is the only code that runs `DeskInfo.exe`. Everything
  that needs the engine asks this interface, so it can be replaced in a test.

## The live preview

The preview pane shows the primary monitor as it would look with your **unsaved** settings.
`vm.Changed()` (re)starts a 350 ms timer, the same debounce idea as the engine's watcher: while
you keep typing, only the last change renders. Then `RenderPreviewAsync` writes the config to a
temporary file and runs `DeskInfo.exe --preview ...`, so the preview is drawn by exactly the
same code as the real wallpaper. A preview that finishes after a newer one was asked for is
thrown away.

The preview runs on a copy of the profile in a temporary folder, so
`ProfileFiles.ForPreview` gives its pictures full paths first.

## The Content editor

The Content page is a rich-text editor, like BgInfo's: each paragraph is one line of the panel,
written as *label*, Tab, *value*. The toolbar changes font, size, bold, italic, underline,
colour, bullets and alignment, and inserts fields, pictures and separators. **Insert field**
opens a search box over a list of every field (from `DeskInfo.exe --tokens --json`); the list
shows them all until you type, then only the matches. Click one or press Enter to insert it.
(It's a plain `ListView` in the flyout: an `AutoSuggestBox`'s own pop-up never opened inside the
toolbar's flyout, so its list stayed empty.)

The editor is a WinUI `RichEditBox`, but `config.json` stores lines as text with markup:

```json
{ "label": "{style:b}User{/style}", "value": "{Domain}\\{UserName}", "style": { "bullet": true } }
```

`Editor/LineDocument.cs` translates between the two (the Adapter pattern):

| Direction | What happens |
|---|---|
| `Write` (config → editor) | Each line becomes a paragraph. `{style:...}` spans become character formatting, `{picture:...}` becomes an inline image whose alt text is the token, and bullets and alignment become paragraph formatting. |
| `Read` (editor → config) | Walks the paragraphs, splits each at its first Tab, and turns runs of formatting back into `{style:...}` spans. Only what differs from the panel's own defaults (`PanelLooks`) is written, so an untouched line stays plain text. |

Two details keep the round trip exact:

- **Fields are never split.** `{OS}` is one unit: if you make half of it italic, the whole
  field takes the look of its first character.
- **The editor's substitutions are undone.** It shows "Segoe UI" as "Segoe UI Variable", and
  it can't draw see-through text, so a colour with alpha is shown blended over the panel
  colour. `Editor/DisplayMap.cs` remembers each substitution and maps it back when reading, so
  opening and saving a profile never changes it.

New text takes the look of the character before it, so after Enter the editor resets to the
label look, and Tab (which types a tab here; Ctrl+Tab leaves the editor) switches to the value
look.

## Pictures

**Insert picture** shows a file dialog. A picture in the profile's own folder is stored as a
**relative** path (`ProfileFiles.StoredPath`), so the profile and its pictures can be copied
together. When a profile imported from BgInfo is saved, `ProfileFiles.SaveAsync` copies its
pictures from DeskInfo's import folder to the profile's folder and makes their paths relative.

## Errors

Nothing fails silently. Async work started from an event handler goes through
`TaskExtensions.Forget(task, what, onError)` (`Services/Log.cs`), which logs the exception to
`%LOCALAPPDATA%\DeskInfo\deskinfo.log` (lines start with `[settings]`) and shows it in the
status bar. Unhandled exceptions are logged too.

## Where things are

| File | What |
|---|---|
| [`Program.cs`](../../settings/Program.cs) | the entry point `DeskInfo.exe` calls (`deskinfo_ui_main`), and `Main` for Debug runs |
| [`App.xaml.cs`](../../settings/App.xaml.cs) | opens the settings or the info window for the profile it's given |
| [`MainWindow.xaml`](../../settings/MainWindow.xaml) + `.cs` | title bar, navigation, file commands, preview, window sizing and the narrow layout, and BgInfo's countdown (`StartCountdown`: any click or key stops it; when it runs out the window closes and DeskInfo.exe draws, [chapter 9](09-one-program.md)) |
| [`ViewModels/MainViewModel.cs`](../../settings/ViewModels/MainViewModel.cs) | the open profile, open/save/apply, the preview timer |
| [`Views/Ui.cs`](../../settings/Views/Ui.cs) | builds cards, toggles, numbers, colour buttons |
| [`Views/SettingsPages.cs`](../../settings/Views/SettingsPages.cs) | Appearance, Layout, Background and Behavior |
| [`Views/ContentView.cs`](../../settings/Views/ContentView.cs) | the Content page: editor and toolbar |
| [`Editor/`](../../settings/Editor/) | `LineDocument` (config ↔ editor), `DisplayMap`, `PictureStore` |
| [`Text/`](../../settings/Text/) | parsing `{style:}` and `{picture:}` markup, colour text |
| [`Services/`](../../settings/Services/) | running the engine, files and pictures, the log, the Run key |
| [`Views/InfoWindow.cs`](../../settings/Views/InfoWindow.cs) | the small `--info` window: a good first read |

In a Debug build, `DESKINFO_SELFTEST=1` makes the window edit the Content page through its own
code paths after it opens (bold, colour, a new bulleted line with a picture), save, and write
`SELFTEST PASS`/`FAIL` lines to the log. See `Views/ContentView.SelfTest.cs`. It **saves the
profile it opened**, so point it at a copy:

```powershell
Copy-Item "$env:APPDATA\DeskInfo\config.json" "$env:TEMP\selftest.json"
$env:DESKINFO_SELFTEST = '1'
.\bin\Debug\net10.0-windows10.0.26100.0\win-x64\DeskInfo.exe --config "$env:TEMP\selftest.json"
```

One thing about the editor that is easy to get wrong: a `RichEditBox` raises `TextChanged` for
every text *and formatting* step, and only after the code that made them has returned. Writing a
profile into the editor raises about 500 of them, after any "loading" flag is off again. So
`ContentView` only notes them (`EditorChanged`) and reads the editor once, at low priority, when
they've all arrived (`HandleEdits`); and only a change to the config counts as an edit. Reading
the editor back on every event made the window allocate about 760 MB in its first seconds.

Next: [Tests and CI](07-tests-and-ci.md), then [One program](09-one-program.md) for how this
C# code ends up inside `DeskInfo.exe --settings`.
