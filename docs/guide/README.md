# Understanding DeskInfo: a guide for students

This guide is for someone in a second programming course: you're comfortable with Java or
Python, you met C or C++ a while ago, and pointers, C strings and structs never quite clicked.
You don't need to know Rust or Windows programming. Each chapter explains the ideas, then points
you at the real code that uses them.

## What DeskInfo does

DeskInfo writes information about your computer (its name, IP address, Windows version, free disk
space...) onto your desktop wallpaper. IT departments use this kind of tool so that anyone looking
at a screen, or at a screenshot in a support ticket, can see which machine it is.

Microsoft's classic tool for this is **BgInfo**. BgInfo has a well-known problem: it makes *one*
image for all your monitors. Plug a laptop into a dock and the monitors change size, but the
image doesn't, so Windows tiles it or squashes it and the desktop looks broken until BgInfo runs
again. DeskInfo makes **one image per monitor, at that monitor's exact size**, and redraws
automatically when monitors change.

## One program, three kinds of process

Like BgInfo, DeskInfo is one program, `DeskInfo.exe`. What a process does depends on how it was
started:

```mermaid
flowchart LR
    S["DeskInfo.exe --settings<br/>(loads DeskInfo.dll: the window)"] -- "edits" --> C[(config.json)]
    S -- "runs with --preview,<br/>--install, --fonts ..." --> E
    W["DeskInfo.exe --watch<br/>(watcher, always running)"] -- "starts on every change" --> R["DeskInfo.exe --redraw<br/>(draws, then exits)"]
    R -- "reads" --> C
    R -- "sets" --> D[["Desktop wallpaper"]]
    E["DeskInfo.exe<br/>(one-off commands)"] -- "reads" --> C
```

## Map of the repository

| Folder | What's in it |
|---|---|
| `engine/` | `DeskInfo.exe`: collects the information, draws the images, sets the wallpaper, watches for changes, and opens the windows. About 9,800 lines of Rust, counting comments and tests. |
| `settings/` | `DeskInfo.dll`: the settings window (live preview, rich-text editor for the lines) and the info window, which `DeskInfo.exe` loads only when one opens. C# WinUI 3, compiled with Native AOT. Its `dotnet publish` builds the whole app. |
| `art/` | The app icon: three SVG drawings (one per size range) and `make-icon.ps1`, which turns them into `settings/Assets/AppIcon.ico`. |
| `ci/` | Test scripts that GitHub runs on a real Windows machine after every change. |
| `samples/` | BgInfo `.bgi` files, each changing one setting, used to work out the format. |
| `tools/` | Python scripts that read, compare and write `.bgi` files, with their tests. |
| `.github/workflows/` | The instructions for those automatic builds and tests. |
| `docs/` | This guide, plus reference pages and design notes. |

## Reading order

1. [The big picture](01-big-picture.md): which program does what, and which files it keeps.
2. [Rust for Java and Python programmers](02-rust-for-java-and-python.md): only the parts this project uses.
3. [Pointers, strings and structs, gently](03-pointers-strings-structs.md): the C ideas you need, with Java comparisons.
4. [Windows concepts](04-windows-concepts.md): windows and messages, handles, DLLs, COM, the registry, WMI.
5. [One redraw, step by step](05-one-redraw-step-by-step.md): follow a dock event through the code.
6. [The settings window](06-settings-app.md): the view model, the live preview, and the rich-text editor.
7. [Tests and CI](07-tests-and-ci.md): how changes are checked.
8. [Exercises](08-exercises.md): changes to try, with hints.
9. [One program](09-one-program.md): how the C# windows live inside `DeskInfo.exe` without
   costing the watcher anything (DLLs, the Rust↔C# boundary, the installed runtime, packing the
   window into the exe). Read it after chapter 6, or before exercise 9.

Side trip: never really understood Unicode, UTF-8 or UTF-16? Read
[Text in computers, from zero](text-encoding.md) before chapter 3. It assumes you know nothing
about text encoding and includes the history of how we ended up with two encodings.

Side trip after chapter 3: [Reading a file format nobody documented](bgi-import.md) follows a
BgInfo `.bgi` file from raw bytes to a DeskInfo profile: records, RTF, a bitmap stored as a
struct, bits and shifts, writing a PNG, and hashing.

Look up unfamiliar words in the [glossary](glossary.md).

## Where to start in the code

- [`engine/src/main.rs`](../../engine/src/main.rs): about 80 lines. Every file in the engine is listed there.
- [`engine/src/commands.rs`](../../engine/src/commands.rs): one `match` with one arm per command. It's the table of contents of the program.
- [`engine/src/engine.rs`](../../engine/src/engine.rs): the heart. `apply` lists the steps of a redraw.
- [`engine/src/ui.rs`](../../engine/src/ui.rs) and [`settings/Program.cs`](../../settings/Program.cs): the two sides of the one function where Rust calls the C# windows.

Every source file starts with a comment that says what it does and which chapter explains its
ideas. Comments marked `SAFETY:` explain in plain words what an `unsafe` block is doing.
