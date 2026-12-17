# Glossary

One line each. The chapter in brackets explains it more fully; [T] is
[Text in computers, from zero](text-encoding.md) and [B] is
[Reading a file format nobody documented](bgi-import.md).

| Term | Meaning |
|---|---|
| **Alpha / premultiplied alpha** | How solid a pixel is (255 solid, 0 invisible). "Premultiplied": the colours are already multiplied by it, so an invisible pixel is all zeros. [4] |
| **Application manifest** | XML inside an exe telling Windows how to treat it: DPI, long paths, UTF-8, which Windows versions it knows. [9] |
| **ASCII** | The 1963 table of 128 characters (English letters, digits, punctuation); the first 128 Unicode code points. [T] |
| **Baseline** | The line letters stand on. A label and its value, and pictures inside text, are lined up on it. [5] |
| **Bit shift / mask** (`<<`, `>>`, `&`) | Moving a number's bits left or right, and keeping only some of them with `&`. [B] |
| **BOM (byte order mark)** | The character `U+FEFF` at the start of a file, saying which byte order its UTF-16 uses. [T] |
| **Borrow** (`&x`, `&mut x`) | Using a value without owning it; Rust checks it can't outlive the owner. [2] |
| **BSTR** | COM's string type: UTF-16 with its length stored in front. [3] |
| **Byte order / endianness** | Which byte of a multi-byte number comes first. Windows is little-endian: low byte first. [T] |
| **Callback** | A function you hand over for someone else to call later, like a Java listener. [4] |
| **`cbSize`** | "Count of bytes": a struct's first field, set to its own size so Windows knows its version. [3] |
| **`Cell` / `RefCell`** | Let a value be changed through a shared `&` reference; `RefCell` checks the borrowing rules while the program runs. [2] |
| **Checksum / CRC** | A small number computed from data so a reader can tell it was damaged. PNG uses CRC-32. [B] |
| **CI** | Continuous integration: every push is built and tested automatically. [7] |
| **Clippy** | Rust's linter. [7] |
| **Code point** | The number Unicode gives a character: `A` = 65, `€` = 8364. [3], [T] |
| **Closure** | An anonymous function that can use variables from around it; Rust's lambda. [2] |
| **COM** | Component Object Model: how Windows hands out objects through interfaces. [4] |
| **Commit charge** | Memory Windows has promised a process, whether or not it's been touched; what "private bytes" counts. [9] |
| **Crate** | A Rust package (like a Maven artifact or a pip package). `engine` and `settings` are crates. |
| **Debounce** | Wait until events stop arriving for a while, then act once. [5] |
| **Delay-load** | Load a DLL the first time it's used instead of at program start. [4] |
| **Dereference** (`*p`) | Follow a pointer to the value it points to. [3] |
| **DIB** | Device-independent bitmap: the pixels inside a `.bmp` file, after a `BITMAPINFOHEADER` struct. [3], [B] |
| **DIP** | Device-independent pixel: a pixel at 100 % scaling (96 DPI). [4] |
| **DirectWrite / Direct2D** | Windows' text and 2D drawing libraries. [4] |
| **DLL** | A file of shared code loaded into programs, like a `.jar`. [4] |
| **DPI** | Dots per inch: how dense a screen's pixels are. 96 = 100 % scaling. [4] |
| **Enum (Rust)** | A type that's one of several cases, each of which can carry data. [2] |
| **Encoding** | The rule for storing code points as bytes, e.g. UTF-8 or UTF-16. [3], [T] |
| **Event (Windows)** | A handle that's signalled or not; threads can sleep until it's signalled. [4] |
| **Event loop / message loop** | Wait for something to happen, handle it, repeat. [4] |
| **FILETIME** | Time as 100-nanosecond steps since 1601, in two 32-bit halves. (`win.rs`) |
| **Framework package** | An MSIX package other apps use, like a shared library installed once: the Windows App Runtime is one. A program asks Windows to add it to its *package graph* (dynamic dependencies). [9] |
| **Handle** | An opaque number standing for something Windows opened for you (`HWND`, `HKEY`...). [4] |
| **Hash** | A short fingerprint of some data: the same data always gives the same hash. Imported pictures are named with one (FNV-1a). [B] |
| **HSTRING** | A Windows string that Rust frees automatically; made with `to_hstring`. [3] |
| **`impl`** | A block of methods for a type, or the implementation of a trait for it. [2] |
| **Import table** | The list of DLLs (and functions in them) an exe needs; Windows loads them all at start, unless delay-loaded. [9] |
| **Inline object** | Something DirectWrite places in a line of text like a character. DeskInfo's pictures inside text are inline objects. [4] |
| **Lifetime** (`'a`) | A label saying how long a borrowed reference must stay valid. [2] |
| **Linked list** | Items each holding a pointer to the next; Windows uses them for adapter lists. [3] |
| **`LoadLibrary` / `GetProcAddress`** | Load a DLL while running and look up a function in it by name, like Java's `Class.forName`. [9] |
| **`match`** | A `switch` that must handle every case. [2] |
| **Message (Windows)** | A notification sent to a window, like `WM_DISPLAYCHANGE`. [4] |
| **Metafile (WMF / EMF)** | Windows' old format that records drawing commands. BgInfo wraps inserted pictures in one. [B] |
| **Mojibake** | Garbled text such as `cafÃ©`, caused by decoding bytes with the wrong encoding. [T] |
| **Module** | A Rust file or folder of code, with its own private items. [2] |
| **Native AOT** | Compiling .NET code ahead of time to machine code, so no .NET install is needed. [6], [9] |
| **Nibble** | Half a byte: 4 bits, one hex digit. [B] |
| **`Option<T>`** | `Some(value)` or `None`: Rust's replacement for null. [2] |
| **Out parameter** | A struct you pass by address for a function to fill in. [3] |
| **Ownership** | Each value has one owner and is freed when the owner goes away. [2] |
| **P/Invoke, `UnmanagedCallersOnly`** | C# calling a C function, and a C# function made callable from C. [9] |
| **PNG** | A picture format that compresses without losing anything: a signature, then checksummed chunks. [B] |
| **Pointer** | A memory address; a Java reference you can see. [3] |
| **Private-use character** | Unicode code points like `U+E000` left for programs' own use. DeskInfo marks pictures in text with two of them. [5] |
| **Process** | A running program with its own memory. [4] |
| **`PWSTR` / `PCWSTR`** | Pointer to a UTF-16 string ending in 0 (the C one is read-only). [3] |
| **Recreating a format** | Writing your own reader for a file format by studying the files a program saves: change one setting, save, compare. DeskInfo's `.bgi` importer is recreated this way; BgInfo itself is never taken apart, which its licence forbids. [B] |
| **Registry** | Windows' settings database of keys and values. [4] |
| **Relative path** | A path without a drive, like `logo.png`, found from a starting folder: for pictures, the profile's folder. [6] |
| **`Result<T, E>`** | `Ok(value)` or `Err(error)`: Rust's replacement for exceptions. [2] |
| **RTF** | Rich Text Format: text plus control words like `\b` (bold) and `{ }` groups. BgInfo keeps its layout in it. [B] |
| **Slice** (`&str`, `&[T]`) | A borrowed view into part of a string or list. [2] |
| **Smoke test** | A quick end-to-end run of the real program to check nothing is badly broken. [7] |
| **Stride** | The length in bytes of one row of pixels in memory, padding included. [B] |
| **Struct** | A named bundle of fields. [2], [3] |
| **Surrogate pair** | Two 16-bit UTF-16 units that together make one rare character, like an emoji. [3], [T] |
| **SYSTEMTIME** | A date and time as separate year/month/day/... fields. (`win.rs`) |
| **Thread** | One line of execution inside a process. [4] |
| **Token** | A `{Name}` in a line's value that's replaced with real information. [5] |
| **Trait** | Rust's interface. [2] |
| **Twip** | 1/1440 of an inch (1/20 of a point): RTF's unit for sizes. [B] |
| **Unicode** | One worldwide list giving every character a number (code point). Not an encoding by itself. [T] |
| **Union** | Several fields sharing the same memory, with a tag saying which is valid. [3] |
| **Unmanaged / managed code** | Plain machine code (Rust, C) versus code run by the .NET runtime with a garbage collector. [9] |
| **`unsafe`** | A block where Rust lets you call C and use raw pointers, on your promise it's correct. [2] |
| **UTF-16 / "wide"** | An encoding with 2 bytes per character (4 for emoji); what Windows and Java's `char` use. [3], [T] |
| **UTF-8** | An encoding with 1 to 4 bytes per character; plain English is 1 byte. What Rust, Linux and the web use. [3], [T] |
| **Vec** | A growable list, like `ArrayList`. [2] |
| **WIC** | Windows Imaging Component: reads and writes image files. [4] |
| **Window procedure** | The function that handles a window's messages. [4] |
| **WMI** | A database about the computer's hardware, queried with SQL-like WQL. [4] |
| **Work area** | The screen minus the taskbar. [4] |
| **zlib / deflate** | The compression inside PNG and ZIP files; Java's `Deflater`. [B] |

[2]: 02-rust-for-java-and-python.md
[3]: 03-pointers-strings-structs.md
[4]: 04-windows-concepts.md
[5]: 05-one-redraw-step-by-step.md
[6]: 06-settings-app.md
[7]: 07-tests-and-ci.md
[T]: text-encoding.md
