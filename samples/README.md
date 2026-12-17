# `.bgi` samples

These files were saved with BGInfo 4.34 (`Bginfo64.exe`) using **File › Save As**, on 2026-12-09. They hold only settings chosen for these tests; none of BGInfo's own files are here, and BGInfo's licence doesn't allow adding them. Each file changes one setting from the file before it. The samples are cumulative, so later files keep the earlier changes. Compare any two with `python -I tools/bgi_diff.py A.bgi B.bgi`.

| File | Change from previous | Records that changed |
| ---- | -------------------- | -------------------- |
| `00-default.bgi` | BGInfo first-run defaults | — |
| `01-bg-custom-xpblue.bgi` | Background: "Use these settings", colour preset XP | `Background`, `WallpaperUser` |
| `02-wallpaper-span.bgi` | Wallpaper `img0.jpg`, position Span | `Wallpaper`, `WallpaperPos=6` |
| `03-wallpaper-fill-notbehind.bgi` | Position Fill, untick "visible behind text" | `WallpaperPos=5`, `OpaqueTextBox=1` |
| `04-pos-*.bgi` (9 files) | Each cell of the Position grid | `Position` |
| `06-notaskbar-width10_5.bgi` | Untick taskbar compensation, width 10.5″ | `TaskbarAdjust`, `TextWidth2` |
| `07-monitor-primary.bgi` | Primary display monitor | `Monitor=1115` |
| `08-desktops.bgi` | User → None, Console → Update, Remote → None, error ticked | `UserScreen`, `LogonScreen`, `TerminalScreen`, `ErrorNotify` |
| `09-bits-256.bgi`, `10-bits-16.bgi`, `11-bits-24.bgi` | Bitmap colour depth | `MaxColorBits` |
| `12-output-appdata.bgi` | Bitmap › Location: application data directory | `OutputFile` |
| `13-database-mdb-latest.bgi` | Database `.mdb`, most recent run only | `Database`, `DatabaseMRU` |
| `14-custom-fields.bgi` | One custom field of each of the 7 kinds, plus a 64-bit registry field | `UserFields/*` |
| `15-layout-centred-italic20.bgi` | Layout replaced with one centred, italic, 20 pt line holding `<CF WMI>` | `RTF` |
| `90-written-by-parser.bgi` | **Written by `bgi_parse.py`, not by BGInfo.** Default plus red background, top-right anchor, 12″ width, 2 custom fields and an edited layout. BGInfo opens it and shows all of these correctly. | — |

The samples contain paths from the machine that made them, such as the database path in a temp folder and `C:\nonexistent\bginfo-sample.vbs`. None of them contain credentials.
