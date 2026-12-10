# 2. Rust for Java and Python programmers

Only the Rust that DeskInfo uses, compared with what you already know. For more, the free
[Rust Book](https://doc.rust-lang.org/book/) is excellent.

## Variables and types

```rust
let name = "DeskInfo";          // can't be changed (like Java's `final`)
let mut count = 0;              // `mut` = can be changed
let width: u32 = 1920;          // u32 = unsigned 32-bit int; i32 = signed; f32 = float
```

Rust works out most types itself, like Java's `var` or Python. Number types say their size:
`u8` is a byte (0-255), `u64` is like Java's `long` but unsigned, `usize` is the size used for
list indexes.

## Structs: a class with only fields

```rust
pub struct Monitor {
    pub id: String,
    pub index: u32,
    pub primary: bool,
}

impl Monitor {
    fn width(&self) -> u32 { ... }   // a method; `&self` is like Java's `this`
}
```

A `struct` holds data; methods go in a separate `impl` block. There's no inheritance. Make
one with `Monitor { id, index: 0, primary: true }`. `..Default::default()` fills every field
you didn't mention with its default value (you'll see this a lot with Windows structs).

`#[derive(Clone, Debug, PartialEq)]` above a struct asks the compiler to write `clone()`,
`toString()`-style printing and `equals()` for you.

## Enums that carry data

Java enums are a fixed list of constants. Rust enums can carry different data in each case,
like a sealed interface with a record for each case:

```rust
pub enum Command {
    Help,
    Redraw(u32),                                 // carries one number
    Install { watch: bool, recapture: bool },    // carries named fields
    Preview(PreviewArgs),                        // carries a struct
}
```

You take them apart with `match`, which is like a `switch` that **must** handle every case. Add
a new command and forget to handle it, and the program won't compile:

```rust
match command {
    Command::Help => print(HELP),
    Command::Redraw(reasons) => watch::redraw(&cfg, reasons),
    Command::Install { watch, recapture } => { ... }
    _ => {}                                      // "everything else"
}
```

See [`cli.rs`](../../engine/src/cli.rs) `Command` and [`commands.rs`](../../engine/src/commands.rs) `run`.

## No null: `Option`

Rust has no `null`. A value that might be missing has type `Option<T>`, which is either
`Some(value)` or `None`, like Java's `Optional<T>`, but the compiler forces you to check.

```rust
let config: Option<String> = args.value("--config");
match config {
    Some(path) => println!("using {path}"),
    None => println!("using the default"),
}
let path = config.unwrap_or("config.json".to_string());   // value, or a default
if let Some(path) = config { ... }                         // only if it's there
```

## No exceptions: `Result` and `?`

A function that can fail returns `Result<T, E>`: either `Ok(value)` or `Err(error)`. It's like a
Java checked exception, but it's an ordinary return value.

```rust
fn load_image(&self, path: &str) -> Result<Image> {
    let decoder = self.wic.CreateDecoderFromFilename(...)?;   // `?` = on error, return it now
    let frame = decoder.GetFrame(0)?;
    ...
    Ok(Image { ... })
}
```

The `?` after a call means: "if this returned `Err`, stop and return that error to my caller".
It does the job of letting an exception propagate, but you can see every place it can happen.

## Ownership and borrowing: Rust's replacement for a garbage collector

In Java, every object lives on the heap and the garbage collector frees it once nothing refers to
it. Rust has no garbage collector. Instead, **every value has exactly one owner**, and the value
is freed the moment its owner goes out of scope (at the closing `}`).

Other code can **borrow** a value without owning it:

| Syntax | Meaning | Java comparison |
|---|---|---|
| `x` | Give the value away (move). The old name can't be used after. | (no equivalent) |
| `&x` | Lend it read-only. Many readers at once are fine. | passing an object you promise not to change |
| `&mut x` | Lend it with permission to change it. Only one at a time. | passing an object for the method to fill in |
| `x.clone()` | Make an independent copy. | `clone()` |

The compiler checks that nothing is used after it's freed and that nobody changes something
while someone else is reading it. That rules out whole classes of bugs that C and C++ allow.

A **lifetime** like `'a` in `struct Options<'a> { preview_dir: Option<&'a Path> }` just says
"this struct holds a borrowed reference and can't outlive the thing it borrowed".

## Changing things behind `&self`: `Cell` and `RefCell`

The borrow rules above say: through a read-only `&` you can't change anything. Usually that's
what you want. But sometimes an object that everyone shares read-only needs a small private
scratchpad, like a cache. In Java you'd just change a field; Rust needs you to say so:

| Type | What it holds | Java comparison |
|---|---|---|
| `Cell<T>` | A small value you replace whole: `flag.set(true)`, `flag.get()` | a plain field you overwrite |
| `RefCell<T>` | Anything; `borrow()` to read, `borrow_mut()` to change | a field you lock while you use it |
| `Rc<T>` | One value with several owners; freed when the last one goes | an ordinary Java reference |

`RefCell` still enforces "one writer or many readers", but **while the program runs** instead of
at compile time: two `borrow_mut()` at once stop the program with an error.

Two examples, both in drawing pictures:

- `Gfx` (in [`render/mod.rs`](../../engine/src/render/mod.rs)) is shared read-only by all the
  drawing code, but keeps a `RefCell<HashMap<...>>` of pictures it has already loaded, so a
  logo is read once per run rather than once per monitor.
- While the text shadow is drawn, pictures inside the text must not be drawn. The panel and every
  picture object share one `Rc<Cell<bool>>`: the panel sets it to `true` for the shadow and back
  to `false`, and each picture checks it (`render/pictures.rs`, `render/panel.rs` `TextPen`).

## Strings: `String` and `&str`

- `String`: text you own, which can grow (like Java's `StringBuilder`, or Python's `str`).
- `&str`: a borrowed view into some text (a "string slice"), like a `substring` that shares the
  original memory. String literals like `"hello"` are `&str`.

Both are UTF-8. Windows wants UTF-16, which is why there's a whole chapter on
[strings](03-pointers-strings-structs.md) (see
[UTF-8 and UTF-16, from the start](03-pointers-strings-structs.md#utf-8-and-utf-16-from-the-start)).

## Collections

| Rust | Java | Python |
|---|---|---|
| `Vec<T>` | `ArrayList<T>` | `list` |
| `HashMap<K, V>` | `HashMap<K, V>` | `dict` |
| `[u16; 128]` | `short[128]` (fixed size) | |
| `(a, b)` (tuple) | a small record | `tuple` |

Chains like `list.iter().filter(...).map(...).collect()` are like Java streams.

## Closures (lambdas)

```rust
let double = |x| x * 2;                       // Java: x -> x * 2   Python: lambda x: x * 2
monitors.iter().any(|m| m.primary)
```

`move |...| ...` makes the closure take ownership of the variables it uses, which is needed when
it runs later (on another thread, or when a button is clicked).

## Traits: interfaces

```rust
pub trait Source {
    fn get(&mut self, token: &str) -> Option<String>;
}
impl Source for SysInfo { fn get(...) { ... } }
```

A trait is an interface. `&mut dyn Source` is a parameter of "any type that implements `Source`".
[`template.rs`](../../engine/src/template.rs) only knows about `Source`, so its tests can use a fake
one instead of real Windows data.

## Modules and visibility

Each file is a module. A folder with a `mod.rs` is a module containing other modules
(`render/mod.rs` contains `render/text.rs`...). Items are private unless marked `pub`. Private
items are visible inside their own module **and its child modules**, which is why the settings
app keeps its state struct in `app/mod.rs`: every page file is a child and can read it.

## `#[cfg(windows)]` and `#[cfg(test)]`

These compile code only in some situations: `#[cfg(windows)]` only when building for Windows,
`#[cfg(test)]` only for `cargo test`. That's how the Windows-free files can be tested on Linux.

## `unsafe`

Rust checks memory safety for you, except inside `unsafe { ... }` blocks. There you're allowed to
call C functions (all of Windows' API is C) and use raw pointers, and **you** promise it's
correct. In DeskInfo every `unsafe` block has a `// SAFETY:` comment saying, in plain words, why
it's fine: usually "Windows fills in this struct" or "this buffer lives until the call returns".
`unsafe` doesn't turn off the rest of Rust's checks; it only allows those few extra things.

Next: [Pointers, strings and structs, gently](03-pointers-strings-structs.md).
