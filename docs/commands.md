# Command-line reference

`DeskInfo.exe` runs one command per start. Flags are case-insensitive, and the Windows style
(`/watch`) works as well as `--watch`.

```
DeskInfo.exe                      Render once and exit
DeskInfo.exe --watch              Stay running and redraw on dock/undock/DPI/network/unlock/wallpaper change
DeskInfo.exe --install [--watch]  Run at logon (HKCU Run key, no admin needed)
DeskInfo.exe --uninstall          Remove from logon, stop the watcher, restore the wallpaper
DeskInfo.exe --restore            Restore the original wallpaper (stays installed)
DeskInfo.exe --stop               Stop the watcher
DeskInfo.exe --recapture          Treat whatever is on screen now as the new original, then render
DeskInfo.exe --preview [dir] [--out file.png] [--monitor primary|N] [--size WxH --dpi N]
                                  Render PNGs without touching the desktop
DeskInfo.exe --export             Write the inventory row only
DeskInfo.exe --settings           Open the settings app
DeskInfo.exe --edit               Open the config in Notepad
DeskInfo.exe --info               Show the current values in a window
DeskInfo.exe --info-json          Print the current values as JSON
DeskInfo.exe --tokens [--json]    List the available {Fields}
DeskInfo.exe --fonts              List installed font families
DeskInfo.exe --config file.json   Use a specific config file (a "profile"); combines with any command.
                                  A BgInfo .bgi file works too (see configuration.md)
DeskInfo.exe --version
DeskInfo.exe --help                Show this list (also -h or /?)
```

## Details

- **`--install`** without `--watch` renders at logon and exits, like BgInfo. It still fixes the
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
- **`--recapture`**: use this if DeskInfo captured the wrong "original" wallpaper, for example an
  old BgInfo bitmap. Set your real wallpaper, then run `DeskInfo.exe --recapture`.
- **`--redraw <reasons>`** is internal: the watcher uses it to run each redraw in a short-lived
  process. That's why you may briefly see two `DeskInfo.exe` in Task Manager while it redraws.

## Exit codes and errors

`0` means success. On an error DeskInfo prints `Error: ...` and the path of the log, and exits
with `1`. The log is `%LOCALAPPDATA%\DeskInfo\deskinfo.log`.

## Files

| File | Location |
|---|---|
| Config | `config.json` next to `DeskInfo.exe` if present (portable mode), otherwise `%APPDATA%\DeskInfo\config.json` |
| Rendered images | `%LOCALAPPDATA%\DeskInfo\rendered\` |
| Backups of your original wallpapers | `%LOCALAPPDATA%\DeskInfo\originals\` |
| Remembered originals | `%LOCALAPPDATA%\DeskInfo\state.json` |
| Log | `%LOCALAPPDATA%\DeskInfo\deskinfo.log` |
