# 7. Tests and CI

## Unit tests

Rust unit tests live at the bottom of the file they test, in a `mod tests` marked
`#[cfg(test)]` (only compiled when testing). Each `#[test]` function is a test, like a JUnit
`@Test` method, and `assert_eq!(actual, expected)` is `assertEquals`.

```rust
#[test]
fn unknown_token_stays_visible() {
    assert_eq!(expand("{Nope}", &mut src()), "{Nope}");
}
```

`src()` makes a `Fake`: a tiny `Source` backed by a `HashMap`, so the test doesn't need Windows.

The tested files contain no Windows calls, so the tests run on any computer:

```bash
cd engine
cargo test
```

| File | What its tests check |
|---|---|
| [`cli.rs`](../../engine/src/cli.rs) | flags in any case, `/flag` style, which command wins, preview defaults |
| [`config.rs`](../../engine/src/config.rs) | old version-1 files still load, colours, the nine positions |
| [`template.rs`](../../engine/src/template.rs) | tokens, `{{` escapes, empty-token tidying, value limits |
| [`layout.rs`](../../engine/src/layout.rs) | panel placement, Fill/Fit/Center/Stretch/Tile/Span maths |
| [`export.rs`](../../engine/src/export.rs) | CSV escaping, appending and overwriting files |
| [`bgi.rs`](../../engine/src/bgi.rs) | BgInfo records, RTF styles and alignment, all positions, custom fields, pictures, bullets |
| [`picture.rs`](../../engine/src/picture.rs) | bitmaps → PNG and back, CRC against the standard's values, palettes and transparency |

The `bgi.rs` and `picture.rs` tests build their test files in code, byte by byte, rather than
reading real `.bgi` files: each fixture tests one thing and contains nothing private. Real files
are checked by tests marked `#[ignore]`, which only run when asked:

```bash
BGI_FILE=../samples/14-custom-fields.bgi cargo test real_file -- --ignored --nocapture
```

The sample `.bgi` files in [`samples/`](../../samples/README.md) are also read and written back
byte for byte by the Python tests in [`tools/`](../../tools/):

```bash
python -I -m unittest discover -s tools -v
```

The [`.bgi` side trip](bgi-import.md#9-testing-without-the-real-files) explains these tests.

## Smoke tests

The Windows parts can't run on Linux, so GitHub runs **smoke tests** on a real Windows machine
after every push. "Smoke test" means "turn it on and check nothing catches fire": it doesn't
check every detail, but it runs the real program end to end.

[`ci/smoke.ps1`](../../ci/smoke.ps1) (PowerShell) checks that:

- the commands answer (`--version`, `--tokens --json`, `--fonts`, `--info-json`);
- custom fields work (`{env:...}`, `{file:...}`, `{script:...}`, `{wmiq:...}`), and an unknown
  token stays visible;
- previews render for each sample config in [`ci/previews/`](../../ci/previews/), at 1080p/96 DPI
  and 4K/144 DPI;
- pictures are drawn: a logo on its own line and a picture inside a line of text, rendered
  with and without the pictures and the two images compared. Only the deliberately missing
  picture may be reported in the log, and the text outputs must leave pictures out;
- the CSV inventory export appends rows;
- BgInfo's command line works (a `.bgi` named on its own with `/timer:0 /nolicprompt`, and an
  unsupported `/taskbar` is refused), applying the wallpaper to the desktop with `/timer:0`
  works, and restoring it works;
- the watcher starts, does its first redraw in a child process, uses almost no CPU when idle,
  stays within 384 KB of an empty windowed program
  ([`examples/floor.rs`](../../engine/examples/floor.rs)), loads no drawing or WMI libraries
  and none of the settings window's (`DeskInfo.dll`, .NET, WinUI), and stops on `--stop`.

These run against the published `DeskInfo.exe`, the single file people download, so they also
prove that the settings window packed inside it costs the watcher nothing.

[`ci/settings-smoke.ps1`](../../ci/settings-smoke.ps1) runs `DeskInfo.exe --settings` and
`--info` (after installing the Windows App Runtime, which a fresh runner doesn't have), finds
the window in the copy DeskInfo unpacks it into, checks each window appears and that
`DeskInfo.dll` really loaded (if it can't, DeskInfo
quietly falls back to Notepad or a message box, which would otherwise look like a pass), and
takes screenshots. It opens **Insert field** through UI Automation and checks the list holds
every field before anything is typed and fewer after typing `ip`. Then it checks BgInfo's
countdown: `DeskInfo.exe /timer:5` opens the window,
and with nobody touching it, the window closes by itself and the desktop is drawn.

## CI: what runs on every push

**CI** (continuous integration) means every change is built and tested automatically. The steps
are in [`.github/workflows/build.yml`](../../.github/workflows/build.yml):

```mermaid
flowchart LR
    P[git push] --> C["checks (x64)<br/>cargo test, fmt, clippy,<br/>dotnet build (warnings are errors)"]
    C --> B["publish (x64, arm64)<br/>DeskInfo.dll, then DeskInfo.exe<br/>with it packed inside"]
    B --> S["smoke tests (x64)<br/>engine, watcher memory,<br/>settings window"]
    S --> K["DeskInfo-win-*.exe, screenshots,<br/>release on v* tags"]
```

It's one job per architecture, because one `dotnet publish` builds the whole app (see
[chapter 9](09-one-program.md)). The x64 runner can't run arm64 code, so the arm64 job only
builds.

`clippy` is Rust's linter: it flags code that works but could be clearer or is probably a
mistake. CI runs it with `-D warnings`, so any warning fails the build.

## Running things yourself

On Windows, with [Rust installed](https://rustup.rs):

```bash
cd engine
cargo test
cargo clippy -- -D warnings
cargo build --release
target\release\DeskInfo.exe --preview shots
```

With the .NET 10 SDK too, build the whole app and run the same smoke tests as CI (from
PowerShell, in the repository root):

```powershell
cd settings; dotnet publish -c Release -r win-x64 -o ..\dist\DeskInfo; cd ..
./ci/settings-smoke.ps1 -Dir dist/DeskInfo -Out settings-smoke
```

`ci/smoke.ps1` also changes your real wallpaper (and puts it back with `--restore`), so it's
best left to CI.

On Linux or macOS you can run the unit tests, and check that the Windows code compiles:

```bash
rustup target add x86_64-pc-windows-msvc
cargo clippy --target x86_64-pc-windows-msvc -- -D warnings
```

Next: [Exercises](08-exercises.md).
