# 3. Pointers, strings and structs, gently

Windows' programming interface is written in C. To use it from Rust you need three C ideas:
pointers, C strings and structs. This chapter explains each one using Java as the starting
point, then shows where DeskInfo uses it.

## Pointers

### A pointer is a Java reference you can see

In Java, when you write

```java
StringBuilder sb = new StringBuilder();
```

`sb` doesn't hold the object; it holds *where the object is*. That's a reference. Java hides
the "where" from you: you can't print it, change it, or do arithmetic on it.

A **pointer** is exactly that "where", a memory address (just a number), but out in the open:

```
memory:   address 1000   1001   1002   1003   1004 ...
          ┌──────┬──────┬──────┬──────┬──────┐
          │  'H' │  'i' │   0  │  ... │  ... │
          └──────┴──────┴──────┴──────┴──────┘
              ▲
   p = 1000 ──┘      (p "points to" the 'H')
```

### Dereferencing = "follow the pointer"

**Dereferencing** means going to the address and using what's there. In C it's `*p`; in Rust
it's also `*p` (for raw pointers) or `&*p` ("follow it and borrow what's there").

| | C | Rust | Java |
|---|---|---|---|
| a pointer to a `T` | `T*` | `*const T` / `*mut T` | (any object variable) |
| follow it | `*p` | `*p` (in `unsafe`) | `obj.field` does it for you |
| "points nowhere" | `NULL` | `p.is_null()` | `null` |
| the address of `x` | `&x` | `&x` / `&mut x` | (not possible) |
| one item further on | `p + 1` | `p.add(1)` | (not possible) |

Java does the dereferencing for you every time you write `obj.field`. In C and in `unsafe`
Rust you do it yourself, and nothing stops you following a pointer to memory that has been
freed or never held what you think. That's why pointer code in DeskInfo is kept in a few small
functions, with a `SAFETY:` comment saying why each step is correct.

### Real example: reading an IP address out of raw bytes

Windows gives us an IP address as "a pointer to some bytes, and how many". The C headers say
the layout is:

```
IPv4:  [family: 2 bytes][port: 2 bytes][address: 4 bytes] ...
         offset 0          offset 2       offset 4
```

From [`sysinfo/network.rs`](../../engine/src/sysinfo/network.rs) `read_ip`:

```rust
let p = socket_address.lpSockaddr as *const u8;      // treat it as "pointer to bytes"
if p.is_null() { return None; }                      // like checking for null in Java
unsafe {
    let family = u16::from_ne_bytes([*p, *p.add(1)]); // bytes 0 and 1
    if family == AF_INET.0 && length >= 8 {
        // bytes 4, 5, 6, 7 are the four numbers of an address like 192.168.1.20
        let ip = Ipv4Addr::new(*p.add(4), *p.add(5), *p.add(6), *p.add(7));
        ...
```

`*p.add(4)` reads as: "start at `p`, move 4 bytes on, and take the byte that's there".

### Linked lists you can see

Java's `LinkedList` is a chain of node objects, each with a `next` reference. Windows hands us
network adapters the same way, except the `next` is a raw pointer and the last one is null.
From `read_adapters` in the same file:

```rust
let mut node = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
while !node.is_null() {
    let raw = unsafe { &*node };   // follow the pointer, borrow the struct there
    node = raw.Next;               // move to the next one
    ...
}
```

It's exactly the loop you'd write in Java: `for (Node n = head; n != null; n = n.next)`.

## Strings

### C strings end with a zero

A Java `String` is an object that knows its own length. A C string is just a pointer to the
first character; the string goes on until a character with the value **0**:

```
"Hi" in C:   'H'  'i'  0
              ▲
              └── the pointer you pass around
```

There's no length stored anywhere. Functions find the end by looking for the 0. Forget the 0
and they keep reading whatever memory comes next.

### Windows uses UTF-16 ("wide" strings)

Windows stores text as UTF-16: two bytes per character for normal text (like Java's `char`).
Rust's `String` is UTF-8. So every string crossing the border is converted:

| Direction | Helper (in [`win.rs`](../../engine/src/win.rs)) | What it does |
|---|---|---|
| Rust → Windows | `to_hstring("text")` | makes a UTF-16 copy with the 0 at the end |
| Windows filled our buffer → Rust | `string_from_utf16(&buffer)` | reads up to the first 0 |
| Windows allocated it → Rust | `take_com_string(p)` | copies it, then frees Windows' copy |

### Decoding Windows' type names

Windows type names look scary but they're abbreviations:

| Name | Read it as | Meaning |
|---|---|---|
| `PWSTR` | **P**ointer to **W**ide **STR**ing | pointer to UTF-16 text ending in 0 |
| `PCWSTR` | **P**ointer to **C**onstant **W**ide **STR**ing | the same, read-only |
| `HSTRING` | a string **H**andle | Windows' reference-counted string; Rust frees it for you |
| `BSTR` | **B**asic **STR**ing | COM's string type (stores its length too) |
| `LP...` | **L**ong **P**ointer | old name for "pointer" (`lpSockaddr`) |
| `dw...`, `cb...`, `sz...` | **d**ouble **w**ord (u32), **c**ount of **b**ytes, **s**tring ending in **z**ero | field-name prefixes |

### The two-step: "how big?" then "fill this"

C functions can't return a `String` of any length, so the caller provides a buffer. Many
Windows functions are called twice: once to ask how big the buffer must be, once to fill it.
From [`sysinfo/system.rs`](../../engine/src/sysinfo/system.rs) `computer_name`:

```rust
let mut length = 0u32;
GetComputerNameExW(kind, None, &mut length);              // 1. "how many characters?"
let mut buffer = vec![0u16; length as usize + 1];         // 2. make room (+1 for the 0)
GetComputerNameExW(kind, Some(PWSTR(buffer.as_mut_ptr())), &mut length);  // 3. fill it
string_from_utf16(&buffer)                                // 4. convert to a Rust String
```

### Who frees the memory?

In Java, nobody: the garbage collector does. In C, whoever allocated it, with the matching
function. When Windows allocates text for us, Rust can't free it (Rust didn't allocate it), so
we must call Windows' free function. [`win.rs`](../../engine/src/win.rs) `take_com_string` does
both steps together so nobody forgets:

```rust
let text = pointer.to_string().unwrap_or_default();   // copy into Rust memory
CoTaskMemFree(Some(pointer.0 as *const _));           // give Windows' copy back
```

`sysinfo/system.rs` `machine_domain` does the same with `NetApiBufferFree`.

## Structs

### A C struct is a class with only public fields

If you learned Java first, think of a C struct as a class with only public fields: no methods,
no constructor, no inheritance. It's a fixed-size block of memory with the fields one after
another:

```rust
// Windows' MEMORYSTATUSEX, simplified
struct MEMORYSTATUSEX {
    dwLength: u32,        // offset 0
    dwMemoryLoad: u32,    // offset 4
    ullTotalPhys: u64,    // offset 8
    ullAvailPhys: u64,    // offset 16
    ...
}
```

Because the layout is fixed, C code anywhere can find `ullTotalPhys` at "8 bytes after the
start". Rust can describe the same layout, so Rust and C can share structs.

### Out parameters: "here's a struct, fill it in"

Many Windows functions don't *return* a struct. You make an empty one and pass its address, and
the function writes into it. This is an **out parameter**. In Java it's like passing an object
for a method to fill:

```java
Point p = new Point();
getCursorPos(p);            // the method sets p.x and p.y
```

```rust
let mut cursor = POINT::default();
GetCursorPos(&mut cursor);  // `&mut cursor` = "here's where to write"
```

### The `cbSize` pattern

Some structs have grown over the years. To know which version you were compiled with, Windows
asks you to put the struct's size in its first field (`cbSize`, "count of bytes", or
`dwLength`). From `sysinfo/system.rs` `memory_status`:

```rust
let mut status = MEMORYSTATUSEX {
    dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,  // "my version is this big"
    ..Default::default()                                     // every other field = 0
};
GlobalMemoryStatusEx(&mut status);                           // Windows fills in the rest
```

You'll see the same in `engine.rs` (`MONITORINFO`), `watch/mod.rs`
(`PROCESS_MEMORY_COUNTERS_EX`) and `watch/tray.rs` (`NOTIFYICONDATAW`).

### Fixed-size text inside a struct

Sometimes a struct has a fixed-size array for text, like the tray tooltip:
`szTip: [u16; 128]`. We copy at most 127 characters in, and the struct's existing zeros mark
the end (see `watch/tray.rs` `icon_data`).

### Unions: one space, several meanings

A few Windows structs (`VARIANT`, `PROPVARIANT`) are **unions**: several fields sharing the same
memory, plus a "tag" field saying which one is valid. It's like a Java `Object` that you check
with `instanceof` before casting. Reading the wrong field gives garbage, which is why those reads
are `unsafe`. See `sysinfo/wmi.rs` `push_variant`.

## Summary

- A **pointer** is an address. **Dereferencing** follows it. Java does both silently.
- A **C string** ends with a 0; Windows' strings are **UTF-16**. Convert at the border.
- A **struct** is a block of fields. Windows **fills in** structs you pass by address, often
  after you set their **size** field.
- When Windows allocates memory for you, **you** give it back.

Next: [Windows concepts](04-windows-concepts.md).
