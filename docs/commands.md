# Command-line reference

`DeskInfo.exe` runs one command per start. Flags are case-insensitive, and the Windows style
(`/watch`) works as well as `--watch`. BgInfo's own command line works too
([below](#bginfos-command-line)).

```
DeskInfo.exe                      Like Bginfo.exe: the settings window with a 10 s countdown, then draw
DeskInfo.exe /timer:0             Draw once and exit, no window (BgInfo's switch)
DeskInfo.exe --watch              Stay running and redraw on dock/undock/DPI/network/unlock/wallpaper change
DeskInfo.exe --install [--watch]  Run at logon (HKCU Run key, no admin needed)
DeskInfo.exe --uninstall          Remove from logon, stop the watcher, restore the wallpaper
DeskInfo.exe --restore            Restore the original wallpaper (stays installed)
DeskInfo.exe --stop               Stop the watcher
DeskInfo.exe --recapture          Treat whatever is on screen now as the new original, then render
DeskInfo.exe --preview [dir] [--out file.png] [--monitor primary|N] [--size WxH --dpi N]
                                  Render PNGs without touching the desktop
DeskInfo.exe --export             Write the inventory row only
DeskInfo.exe --settings           Open the settings window
DeskInfo.exe --edit               Open the config in Notepad
DeskInfo.exe --info               Show the current values in a window
DeskInfo.exe --info-json          Print the current values as JSON
DeskInfo.exe --tokens [--json]    List the available {Fields}
DeskInfo.exe --fonts              List installed font families
DeskInfo.exe --import-bgi f.bgi   Convert a BgInfo file and print {config, notes} as JSON (used by the settings window)
DeskInfo.exe --config file.json   Use a specific config file (a "profile"); combines with any command.
                                  A BgInfo .bgi file works too (see configuration.md)
DeskInfo.exe --version
DeskInfo.exe --help                Show this list (also -h or /?)
```

## BgInfo's command line

With no DeskInfo command, `DeskInfo.exe` starts the way `Bginfo.exe` does, and reads BgInfo's
switches. A script written for BgInfo only needs the exe's path changed:

```bat
CALL "C:\DeskInfo\DeskInfo.exe" "C:\BGInfo\default.bgi" /timer:0 /nolicprompt
```

| BgInfo | DeskInfo |
|---|---|
| `Bginfo.exe` | Opens the settings window with a 10-second countdown. If nobody clicks or types in it, DeskInfo draws the profile and exits. Any click or key press stops the countdown; **Save and apply** then draws, like BgInfo's **Apply**. |
| `<path>` | The profile to use, `.bgi` or `.json`, the same as `--config <path>`. A `.bgi` is read as it is and never changed. Without it, DeskInfo's default profile is used (BgInfo's is in the registry). |
| `/timer:N` | Count down `N` seconds. `/timer:0` draws straight away with no window. `/timer:300` or more turns the countdown off: the window stays until you close it. `/timer N` and `--timer N` work too. |
| `/popup` | Shows the current values in a window, without drawing: `--info`. |
| `/silent` | Never shows an error in a message box. Errors still go to the log. |
| `/log:<file>` | Also appends errors to `<file>`, and shows no message box. (DeskInfo always logs to `%LOCALAPPDATA%\DeskInfo\deskinfo.log` as well.) |
| `/nolicprompt`, `/accepteula` | Accepted. DeskInfo has no licence prompt. |
| `/taskbar`, `/all`, `/rtf` | Not supported. DeskInfo prints why and exits with `2`, so a script doesn't silently do something else. For a tray icon, use `--watch` (it also keeps the info up to date). |

**Error messages.** Like BgInfo, a BgInfo-style start (a double-click, a shortcut, a script
with `/timer:0`) shows errors in a message box unless `/silent` or `/log` is given. When it was
started from a terminal, the error goes to the terminal instead. Other commands never show one.

**At logon.** `--install` without `--watch` registers `DeskInfo.exe /timer:0 /silent`, BgInfo's
usual logon line. Before DeskInfo 2.0, `DeskInfo.exe` on its own drew with no window, so older
installs registered it with no switches. The first time such an entry opens the countdown
window, DeskInfo adds `/timer:0 /silent` to it.

## Details

- **`--install`** without `--watch` renders at logon and exits, like BgInfo (`/timer:0 /silent`). It still fixes the
  tiling, because each image matches its monitor and uses Fill; the text just isn't refreshed
  when you dock until the next logon. With `--watch` the watcher is started at logon instead,
  and also started right away.
- **`--watch`** never polls. It sleeps until Windows reports a display change, DPI or taskbar
  change, network address change, unlock or reconnect, resume from sleep, wallpaper change, or a
  save of the config file. Redraws happen 2 seconds after things go quiet. Only one watcher runs
  at a time.
- **`--preview`** writes one PNG per monitor into `dir` (default: the current folder). `--out`
  writes a single monitor (the primary one unless `--monitor N` says otherwise) to that file.
  `--size 1920x1080 --dpi 144` draws an imaginary display instead of the real ones, which works
  even with no desktop at all (in CI, for example).
- **`--settings`** and **`--info`** open their windows in a process of their own (the tray menu
  starts a new `DeskInfo.exe` for them, so the watcher never loads them). The windows are packed
  inside `DeskInfo.exe`: the first time one opens, it's unpacked with a copy of the exe into
  `%LOCALAPPDATA%\DeskInfo\ui\<build>\`, and that copy shows it (a second `DeskInfo.exe` in
  Task Manager). They need Windows 11 and the Windows App Runtime 2.7 or later installed;
  without them, `--settings` opens the config file in Notepad, `--info` shows a message box, and
  no command draws straight away. Both return when the window is closed.
- **`--recapture`**: use this if DeskInfo captured the wrong "original" wallpaper, for example an
  old BgInfo bitmap. Set your real wallpaper, then run `DeskInfo.exe --recapture`.
- **`--redraw <reasons>`** is internal: the watcher uses it to run each redraw in a short-lived
  process. That's why you may briefly see two `DeskInfo.exe` in Task Manager while it redraws.

## Exit codes and errors

`0` means success. On an error DeskInfo prints `Error: ...` and the path of the log (or shows it
in a message box, see [above](#bginfos-command-line)), and exits with `1`. An unsupported BgInfo
switch exits with `2`. The log is `%LOCALAPPDATA%\DeskInfo\deskinfo.log`.

## Files

| File | Location |
|---|---|
| Config | `config.json` next to `DeskInfo.exe` if present (portable mode), otherwise `%APPDATA%\DeskInfo\config.json` |
| Rendered images | `%LOCALAPPDATA%\DeskInfo\rendered\` |
| Backups of your original wallpapers | `%LOCALAPPDATA%\DeskInfo\originals\` |
| Remembered originals | `%LOCALAPPDATA%\DeskInfo\state.json` |
| Log | `%LOCALAPPDATA%\DeskInfo\deskinfo.log` |
