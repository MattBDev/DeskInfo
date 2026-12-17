# BGInfo `.bgi` file format

This spec was worked out from the `.bgi` files that Sysinternals BGInfo **4.34** saves, on 2026-12-09, by using BGInfo the ordinary way and comparing what it saved. Every statement marked ✅ was confirmed by changing one setting in BGInfo's GUI, saving the file, and diffing it against the previous file (see [`samples/`](../samples/README.md)). Statements marked ❔ are inferred and have not been confirmed.

**Only the saved files were studied, never the program.** BGInfo's licence (the Sysinternals Software License Terms) forbids taking `Bginfo.exe` apart (decompiling or disassembling it) and redistributing it. So nobody has opened, disassembled or debugged BGInfo for this, and nothing of BGInfo is in this repository or needed to build or run DeskInfo. Keep it that way: learn more about the format only by saving files in BGInfo and comparing them, and never commit BGInfo's program files.

Reference implementation: [`tools/bgi_format.py`](../tools/bgi_format.py) (the container) and [`tools/bgi_parse.py`](../tools/bgi_parse.py) (the typed model). The parser reads and rewrites all 23 samples byte for byte, and BGInfo opens a file produced by the writer correctly.

## 1. Container

A `.bgi` file is a serialized copy of the registry values BGInfo keeps under `HKCU\Software\Winternals\BGInfo`. It has no magic number, header, version field or checksum. It is a flat sequence of records. All integers are little-endian `u32`.

```text
record := u32 name_len        ; bytes in name, INCLUDING the trailing NUL
          u8  name[name_len]  ; ANSI (system code page), NUL-terminated
          u32 type            ; REG_* value type or a section marker
          u32 data_len
          u8  data[data_len]
```

| `type`       | Meaning                                         | Data                |
| ------------ | ----------------------------------------------- | ------------------- |
| `1`          | `REG_SZ`                                        | ANSI string + NUL(s) |
| `4`          | `REG_DWORD`                                     | 4 bytes, LE         |
| `0x80008000` | **Section start**: opens subkey `name`          | empty               |
| `0x80008001` | **Section end**: name is `""` (`name_len = 1`)  | empty               |

✅ The only section BGInfo writes is `UserFields`, which holds the custom fields. Sections are not nested. ❔ `REG_EXPAND_SZ` (2), `REG_BINARY` (3) and `REG_MULTI_SZ` (7) never appeared. The reader accepts them so the format stays forward-compatible, and rejects any other type code.

**Encoding.** Names and strings are in the ANSI code page (`cp1252` on US/EU systems). They are not UTF-16. Non-ASCII text in the layout is escaped inside the RTF, so only file paths are affected in practice.

**Record order** as BGInfo writes it: `Background, Position, Monitor, TaskbarAdjust, TextWidth2, OutputFile, Database, DatabaseMRU, Wallpaper, WallpaperPos, WallpaperUser, MaxColorBits, ErrorNotify, UserScreen, LogonScreen, TerminalScreen, OpaqueTextBox, RTF`, then `UserFields` start, the custom fields sorted by name, and the section end. A reader should not depend on this order. A writer that keeps it produces files identical to BGInfo's.

## 2. Settings

| Record | Type | GUI location | Encoding | Default |
| ------ | ---- | ------------ | -------- | ------- |
| `Background` ✅ | DWORD | Background › Background color | Win32 `COLORREF` `0x00BBGGRR` | `0` (black) |
| `WallpaperUser` ✅ | DWORD | Background › Copy user's wallpaper settings | 1 = copy user's settings, 0 = use these settings | `1` |
| `Wallpaper` ✅ | SZ | Background › Wallpaper Bitmap | path, empty = none | `""` |
| `WallpaperPos` ✅ | DWORD | Background › Wallpaper Position | 0 None, 1 Center, 2 Tile, 3 Stretch, 4 Fit, 5 Fill, 6 Span (dropdown index; 5 and 6 confirmed, 0–4 by order) | `0` |
| `OpaqueTextBox` ✅ | DWORD | Background › Make wallpaper visible behind text | **inverted**: 0 = visible (ticked), 1 = opaque | `0` |
| `Position` ✅ | DWORD | Position › Locate on screen | dialog control ID, see §2.1 | `1022` |
| `TextWidth2` ✅ | DWORD | Position › Limit lines to N inches wide | **twips** (inches × 1440) | `31680` (22.0″) |
| `TaskbarAdjust` ✅ | DWORD | Position › Compensate for Taskbar position | bool | `1` |
| `Monitor` ✅/❔ | DWORD | Position › Multiple Monitor Configuration | 1115 = primary, 1116 = all; see §2.2 | `1116` |
| `UserScreen` ✅ | DWORD | Desktops › User Desktop | 0 Do not alter, 1 Update this wallpaper, 2 Change this wallpaper to "(None)" | `1` |
| `LogonScreen` ✅ | DWORD | Desktops › Logon Desktop for Console users | same as `UserScreen` | `0` |
| `TerminalScreen` ✅ | DWORD | Desktops › Logon Desktop for Remote Desktop users | same as `UserScreen` | `0` |
| `ErrorNotify` ✅ | DWORD | Desktops › Display an error when … Logon Desktop … | bool | `0` |
| `MaxColorBits` ✅ | DWORD | Bitmap › colour depth | 0 Match Display, 8, 16, 24 (bits) | `0` |
| `OutputFile` ✅ | SZ | Bitmap › Location… | path with `%VAR%` (unexpanded) | `%Temp%\BGInfo.bmp` |
| `Database` ✅ | SZ | File › Database… path | `.mdb`, `.xls` or `.txt` path, or empty | `""` |
| `DatabaseMRU` ✅ | SZ | File › Database… "Record only the most recent run for each computer" | **odd:** a REG_SZ of 2 bytes, `\x01\x00` = on, `\x00\x00` = off | `\x00\x00` |
| `RTF` ✅ | SZ | the layout editor | RTF document, see §3. Ends in **two** NULs | see sample 00 |

The "Output bitmap" radio buttons (Windows directory, application data, temp, other) only fill in `OutputFile`. No setting of their own is stored. ✅ The paths BGInfo fills in:

- Temp: `%Temp%\BGInfo.bmp`
- Windows directory: `%WinDir%\BGInfo.bmp`
- Application data: `%USERPROFILE%\Local Settings\Application Data\Sysinternals\BGInfo\BGInfo.bmp`

The TXT database format always creates a new record on every run, so BGInfo refuses `DatabaseMRU` = 1 with a `.txt` path.

### 2.1 `Position` values ✅

These are the IDs of the 3×3 radio grid's controls. They are not 0–8:

|            | left | center | right |
| ---------- | ---- | ------ | ----- |
| **top**    | 1019 | 1026   | 1020  |
| **middle** | 1027 | 1028   | 1029  |
| **bottom** | 1021 | 1030   | 1022  |

The corners came first (1019–1022). The edges and centre were added later (1026–1030). IDs 1023–1025 never appeared.

### 2.2 `Monitor` ❔

The dialog has "Primary display monitor" (1115), "All display monitors" (1116) and a disabled 3×3 "Monitor located at" grid. The grid is only enabled on machines with more than one monitor, so its values were not captured. They are probably more control IDs in the same range. The parser keeps any unknown value as a raw integer and logs a warning. `--strict` mode rejects it instead.

### 2.3 Names seen in the binary but never written ❔

The exe also contains `TextCenter`, `WallpaperStyle`, `TileWallpaper`, `WindowPosition`, `FieldIndex` and `FUserFields`. `WallpaperStyle` and `TileWallpaper` are the Windows desktop's own wallpaper values, which BGInfo reads when "Copy user's wallpaper settings" is on. The rest are probably settings from older versions. Readers should **keep unknown records** rather than reject them. `bgi_parse` stores them in `extra` and writes them back unchanged.

## 3. Layout (`RTF`)

The layout is the RichEdit control's RTF output (`{\rtf1\ansi\ansicpg1252 … Riched20 …}`), stored as is. Fonts, sizes, bold, italic, colours and alignment are ordinary RTF:

- **Text colour** comes from the RTF colour table. The default is white, `\cf1` with `{\colortbl ;\red255\green255\blue255;}`.
- **Alignment** is `\qc` / `\qr` on the paragraph. Labels and values line up through a hanging indent and a tab stop at 2 inches: `\fi-2880\li2880\tx2880`.
- **Font size** is `\fsN` in half-points: `\fs24` = 12 pt, `\fs40` = 20 pt.

**Field placeholders** ✅ are written as protected text holding the field name in angle brackets:

```text
Label:\tab\protect <Field Name>\protect0\par
```

Use the regex `\\protect\s?<([^<>]+)>\\protect0` to find them. The field list's **Add** button inserts `Name:\tab\protect <Name>\protect0`. A `<Name>` without `\protect` is ordinary text in the editor. ❔ Whether BGInfo still substitutes such unprotected text at render time was not tested.

The default layout uses all 24 fields in BGInfo's Fields list (❔ assumed to be every built-in field):

`Boot Time, CPU, Default Gateway, DHCP Server, DNS Server, Free Space, Host Name, IE Version, IP Address, Logon Domain, Logon Server, MAC Address, Machine Domain, Memory, Network Card, Network Speed, Network Type, OS Version, Service Pack, Snapshot Time, Subnet Mask, System Type, User Name, Volumes`

## 4. Custom fields (`UserFields` section) ✅

Each custom field is one REG_SZ record:

- **name** = the field identifier. BGInfo allows only English letters, digits, spaces and `_`.
- **data** = a one-character kind code, then the path, then a NUL.

| Code | Kind | Path holds | Example data |
| ---- | ---- | ---------- | ------------ |
| `0` | Registry value | full value path. **64-bit registry view** adds `64` to the hive name | `0HKEY_LOCAL_MACHINE64\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProductName` |
| `1` | Version information for a file | file path | `1C:\Windows\System32\notepad.exe` |
| `2` | Contents of a file | file path | `2C:\Windows\win.ini` |
| `3` | Environment variable | variable name (no `%`) | `3COMPUTERNAME` |
| `4` | VB Script file | `.vbs` path | `4C:\scripts\x.vbs` |
| `5` | Time stamp of a file | file path | `5C:\Windows\System32\notepad.exe` |
| `6` | WMI Query | WQL query | `6SELECT Caption FROM Win32_OperatingSystem` |

BGInfo writes custom fields sorted by name, and the section is present even when it is empty.

**Security note for deskinfo:** kind `4` runs arbitrary VBScript. BGInfo asks before running a script whose file carries an internet zone mark. An importer should not run scripts from imported `.bgi` files without asking the user.

## 5. Notes for implementers

1. **Reading:** follow the record grammar and reject unknown `type` codes and lengths that run past the end of the file. Treat values by name, and keep unknown names.
2. **Writing:** use BGInfo's record order and NUL padding (one NUL, two for `RTF`, two raw bytes for `DatabaseMRU`). The file will then be byte-identical to BGInfo's.
3. **Rendering:** a full layout import needs an RTF reader. `rtf_to_text` in `bgi_parse.py` only produces previews.
4. **Unverified:** the multi-monitor grid values (§2.2), files from other BGInfo versions, and non-ASCII field names or paths under other code pages.

## 6. What DeskInfo does with each setting

DeskInfo's importer is [`engine/src/bgi.rs`](../engine/src/bgi.rs). It reads a `.bgi` file into a
normal DeskInfo profile and lists anything it couldn't convert. The user-facing summary is in
[Using your BgInfo `.bgi` files](configuration.md#using-your-bginfo-bgi-files).

| BGInfo setting | DeskInfo |
| -------------- | -------- |
| `Position` (all nine) | `position` |
| `Monitor` 1115 / 1116 | `monitors`: `Primary` / `All` |
| `Monitor` grid location | `All`, with a note: DeskInfo can't pick one monitor by location |
| `Background`, `Wallpaper`, `WallpaperPos`, `WallpaperUser` | `background` (mode, colour, picture, picture position) |
| `OpaqueTextBox` | `panelColor`: the background colour, or transparent |
| `TextWidth2` (when not the default) | `textWidthLimit`, converted from twips to pixels |
| `RTF` | `lines`: labels, values, fonts, sizes, colours, bold/italic/underline and `\ql`/`\qc`/`\qr` alignment |
| `RTF` pictures (`{\pict ...}`, Edit › Insert Image) | `{picture:...}` fields where the picture was, `width` from `\picwgoal`. `\pngblip` and `\jpegblip` are kept as they are; `\dibitmap`, and the bitmap inside a `\wmetafile` (how RichEdit stores an inserted image), become a PNG. Vector WMF/EMF drawings get a note |
| `RTF` bullets (`{\pntext ...}`) | "• " in front of the label |
| Built-in fields (§3) | DeskInfo tokens such as `{CPU}` and `{IPv4}` |
| Custom fields `0`, `1`, `2`, `3`, `5`, `6` (§4) | `{reg:...}` (the `64` is dropped: DeskInfo is 64-bit), `{fileversion:...}`, `{file:...}`, `{env:...}`, `{filetime:...}`, `{wmiq:...}` |
| Custom field `4` (VB Script) | Not converted, and never run. A note suggests rewriting it in PowerShell for `{script:...}` |
| `Database` | Not converted. A note names the format and points to DeskInfo's CSV/JSON export |
| Desktops, `OutputFile` and the other bitmap settings | Ignored: DeskInfo doesn't need them |
