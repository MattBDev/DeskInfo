# Text in computers: Unicode, UTF-8 and UTF-16 from zero

This page assumes you know **nothing** about how computers store text. It starts at "what is a
byte" and ends with why DeskInfo has to convert every string it hands to Windows. Each section
ends with a **So far** line, so you can check you've got it before moving on.

You don't need this page to read the rest of the guide, but if words like *Unicode*, *UTF-8* or
*encoding* make you uneasy, read it first. It takes about 20 minutes.

**Contents**

1. [Computers only store numbers](#1-computers-only-store-numbers)
2. [Idea 1: give every character a number](#2-idea-1-give-every-character-a-number)
3. [The problem with ASCII](#3-the-problem-with-ascii)
4. [Unicode: one list for every character](#4-unicode-one-list-for-every-character)
5. [How we got here: a short history](#5-how-we-got-here-a-short-history)
6. [Idea 2: an encoding turns numbers into bytes](#6-idea-2-an-encoding-turns-numbers-into-bytes)
7. [UTF-8, step by step](#7-utf-8-step-by-step)
8. [UTF-16, step by step](#8-utf-16-step-by-step)
9. [Side by side](#9-side-by-side)
10. [Where you meet each one](#10-where-you-meet-each-one)
11. [Common mistakes](#11-common-mistakes)
12. [How DeskInfo uses this](#12-how-deskinfo-uses-this)
13. [Try it yourself](#13-try-it-yourself)
14. [Cheat sheet](#14-cheat-sheet)

---

## 1. Computers only store numbers

Memory, files and network messages hold nothing but numbers. There is no "letter A" inside a
computer, only a number that everybody has agreed *means* A.

- A **bit** is a single 0 or 1.
- A **byte** is 8 bits. Eight 0-or-1 slots give 2⁸ = **256** combinations, so one byte holds a
  number from **0 to 255**. Files and memory are measured in bytes.

Programmers usually write bytes in **hexadecimal** ("hex"), base 16. Hex uses the digits `0`–`9`
and then `A`–`F` for 10 to 15. Two hex digits are exactly one byte:

| Decimal | Binary (8 bits) | Hex |
|---|---|---|
| 0 | `0000 0000` | `00` |
| 10 | `0000 1010` | `0A` |
| 65 | `0100 0001` | `41` |
| 255 | `1111 1111` | `FF` |

Each hex digit stands for exactly 4 bits, which is why hex is handy: `41` is `0100` `0001`. In
code you'll see it written `0x41`. Python's `hex(65)` gives `'0x41'`, and Java's
`Integer.toHexString(65)` gives `"41"`.

> **So far:** computers store bytes, numbers from 0 to 255, usually written as two hex digits.

## 2. Idea 1: give every character a number

To store text, we agree on a table: *this number means this character*. The most famous early
table is **ASCII** (American Standard Code for Information Interchange). It has 128 entries,
numbered 0 to 127. A few of them:

| Character | Number | Hex |
|---|---|---|
| space | 32 | `20` |
| `0` | 48 | `30` |
| `9` | 57 | `39` |
| `A` | 65 | `41` |
| `B` | 66 | `42` |
| `a` | 97 | `61` |
| `i` | 105 | `69` |

The word `Hi` is stored as two bytes: `48 69` (H is 72, hex `48`; i is 105, hex `69`).

Numbers 0 to 31 aren't letters at all. They're **control characters**, instructions for old
teleprinters: 10 is "line feed" (move the paper up a line, which is today's `\n`), 13 is "carriage
return" (`\r`), and 7 rings a bell.

You can see this table from languages you know:

```python
ord("A")    # 65   character -> number
chr(65)     # 'A'  number -> character
```

```java
int n = 'A';        // 65: a Java char is really a number
char c = (char) 66; // 'B'
```

> **So far:** a character set is an agreed table from characters to numbers. ASCII is the
> classic one, with 128 characters.

## 3. The problem with ASCII

ASCII was made in the USA for English. It has no `é`, no `ñ`, no `€`, no Greek, Cyrillic, Arabic,
Hindi or Chinese, and of course no emoji.

ASCII only uses numbers up to 127, but a byte goes up to 255. So everyone filled the spare 128
slots (128 to 255) with *their own* characters. These tables were called **code pages**:

| Byte | In Western Europe (Windows-1252) | In Russia (Windows-1251) | In Greece (Windows-1253) |
|---|---|---|---|
| `E9` | `é` | `й` | `ι` |

The same byte meant different letters depending on which table the computer assumed. Send a file
from Paris to Moscow and the words came out wrong. This garbled text even has a name,
**mojibake** (Japanese for roughly "character transformation"). You've probably seen it on the
web:

```python
"café".encode("utf-8").decode("cp1252")   # 'cafÃ©'
"€".encode("utf-8").decode("cp1252")      # 'â‚¬'
```

The text wasn't damaged. It was read with the **wrong table**. And languages like Chinese and
Japanese have thousands of characters, which don't fit in 256 slots no matter what.

> **So far:** one byte per character can't cover the world's languages, and having many
> different tables made text unreadable when it moved between computers.

## 4. Unicode: one list for every character

**Unicode** is the fix: one single, worldwide list that gives *every* character in *every*
writing system its own number, so no two characters ever share one.

- The number is called a **code point**.
- It's written `U+` followed by the number in hex, at least four digits: `A` is `U+0041`, and `€`
  is `U+20AC`.
- The first 128 code points are exactly ASCII, so `A` is still 65.
- There's room for **1,114,112** code points (`U+0000` to `U+10FFFF`). Unicode 17.0 (2025) uses
  159,801 of them, covering modern and historic scripts, symbols, and emoji.

| Character | What it is | Code point | Decimal |
|---|---|---|---|
| `A` | Latin capital A | `U+0041` | 65 |
| `é` | e with acute accent | `U+00E9` | 233 |
| `€` | euro sign | `U+20AC` | 8364 |
| `中` | Chinese "middle" | `U+4E2D` | 20013 |
| `😀` | grinning face | `U+1F600` | 128512 |

**The most important thing on this page:** Unicode is *only the list*. It says `€` is number
8364. It does **not** say how to store 8364 in bytes. 8364 is bigger than 255, so it won't fit in
one byte, and there's more than one sensible way to store it. Those ways are the *encodings* in
section 6.

> **So far:** Unicode gives every character in the world a unique number, called a code point.
> Storing that number as bytes is a separate question.

## 5. How we got here: a short history

The rest of this page makes more sense once you know the story, because UTF-16 is mostly a
historical accident.

### Before computers: telegraph codes (1830s–1870s)

Turning text into codes is older than computers. **Morse code** (1830s–40s) sent letters as
dots and dashes down a wire. In the 1870s, Émile **Baudot** made a code for printing telegraphs
that used 5 on/off signals per character. 2⁵ = 32 combinations isn't enough for letters and
digits, so a special "shift" character switched between two tables. That's an early hint of the
"which table am I in?" problem.

### 1963: ASCII

A committee of the American Standards Association published **ASCII** in 1963: 7 bits, 128
characters, for the teleprinters and early computers of the day. That's why it's full of printer
instructions (line feed, carriage return, bell). The 1967 revision added the lowercase letters.
ASCII is English-only because it was an American standard for American equipment. Around the same
time, IBM used its own, different code, **EBCDIC**, on its mainframes.

### 1970s–1980s: the code-page mess

Computers spread worldwide, and every region filled bytes 128–255 differently:
**ISO 8859-1** ("Latin-1") for Western Europe, Windows-1252, Windows-1251 for Cyrillic,
**Shift JIS** for Japanese, **Big5** for Traditional Chinese, and hundreds more. East Asian
encodings had to mix one- and two-byte characters to fit thousands of symbols. Every program had
to guess which table a file used, and guessed wrong all the time.

### 1987–1991: Unicode is born

In late 1987, three engineers, **Joe Becker** and **Lee Collins** (Xerox) and **Mark Davis**
(Apple), started working on one universal character set. Becker's 1988 paper *Unicode 88* named
it: "uni" for unique, universal and uniform. Unicode, Inc. (the **Unicode Consortium**) was
incorporated on 3 January 1991, and **Unicode 1.0** followed that year. At the same time the
international standards body ISO was building its own universal set, ISO/IEC 10646. The two
projects agreed to merge so the world would have one list, not two.

### The 16-bit bet: Windows NT and Java

Early Unicode made a promise: **16 bits is enough**. 2¹⁶ = 65,536 characters looked like room for
every living language. So the "obvious" way to store text was 2 bytes per character, always. That
fixed-size form was called **UCS-2**.

Two very important systems believed the promise and were built around 16-bit characters:

- **Windows NT** (1993), whose descendants include every Windows you've used since XP.
- **Java** (1995), where `char` is 16 bits for exactly this reason.

JavaScript (1995) made the same choice for its strings.

### September 1992: UTF-8 on a placemat

Meanwhile at Bell Labs, **Ken Thompson** and **Rob Pike** were building an operating system
called Plan 9. They needed Unicode, but switching all their C code and files to 2-byte characters
would break everything that expected ASCII. In September 1992, according to Pike, Thompson
sketched a new encoding on a placemat in a New Jersey diner, and they had it working within days.
That design is **UTF-8**. Its trick: ASCII text stays exactly the same bytes, and everything else
uses 2–4 bytes. You'll see how in section 7.

### 1996: 16 bits wasn't enough

By the mid-1990s it was clear 65,536 wouldn't do: there were tens of thousands more Chinese,
Japanese and Korean characters, historic scripts, and mathematical symbols to add. **Unicode 2.0**
(July 1996) grew the list to 1,114,112 code points, up to `U+10FFFF`.

That broke the 16-bit promise, and Windows and Java were already shipped. The fix was **UTF-16**:
keep 2 bytes for the first 65,536 characters, and store the rest as *two* 16-bit pieces, called a
**surrogate pair** (section 8). Old UCS-2 text was still valid UTF-16, so nothing already written
broke. Java caught up properly in Java 5 (2004), which added methods like `codePointAt` that
understand surrogate pairs.

### 2008 onwards: UTF-8 wins the web

UTF-8 became the most common encoding on the web in 2008. Today (2026) about **99 %** of websites
use it. Linux, macOS files, JSON, HTML, email, Python 3 source files and Rust all default to
UTF-8.

### 2010: emoji

Japanese mobile carriers (NTT DoCoMo, KDDI, SoftBank) each had their own set of little pictures
called **emoji**, and a message sent between carriers often arrived as junk boxes. To fix that,
**Unicode 6.0** (October 2010) added the carriers' emoji. Most of them live above `U+FFFF`, so
every emoji in a Java or Windows string is a surrogate pair. That's how many programmers first
discovered that "one `char` = one character" was never quite true.

### Today

Two worlds live side by side:

- **UTF-16 inside**: Windows' APIs, Java, JavaScript and C#. Changing would break decades of
  software. (Windows 10 version 1903, in 2019, added an opt-in way for a program to use UTF-8
  with the older "A" functions, but the core of Windows is still UTF-16.)
- **UTF-8 everywhere else**: files, the web, Linux, and newer languages like **Rust**
  (1.0 in 2015), Go and Swift (Swift 5 switched its strings to UTF-8).

DeskInfo sits exactly on that border: it's written in Rust (UTF-8) and talks to Windows
(UTF-16). That's why it converts every string that crosses between them.

> **So far:** ASCII was English-only, code pages were a mess, and Unicode fixed the list.
> Windows and Java bet early on 16 bits and kept UTF-16. UTF-8 came later and won almost
> everywhere else.

## 6. Idea 2: an encoding turns numbers into bytes

Now the second half. An **encoding** is a rule for turning code points into bytes (*encoding*)
and back (*decoding*):

```
character  ──Unicode──►  code point  ──encoding──►  bytes
   '€'                     8364                   E2 82 AC   (in UTF-8)
                                                  AC 20      (in UTF-16)
```

UTF-8 and UTF-16 are both encodings of **the same Unicode numbers**. They're like writing a phone
number as `555-0123` or `5550123`: same number, different way of writing it down. Any Unicode
text can be converted from one to the other and back without losing anything.

"UTF" stands for *Unicode Transformation Format*. The number is the size of the building block in
bits: UTF-8 works in 8-bit pieces (bytes), and UTF-16 in 16-bit pieces (pairs of bytes).

**Why not just use 4 bytes for every character?** 4 bytes holds any code point, and that
encoding exists: **UTF-32**. It's simple, but English text becomes four times bigger, mostly
zeros: `A` is `41 00 00 00`. Hardly anything stores text that way.

> **So far:** Unicode says which number; an encoding says which bytes. UTF-8 and UTF-16 are two
> encodings of the same numbers.

## 7. UTF-8, step by step

UTF-8 uses **1 to 4 bytes** per character. Small code points get fewer bytes:

| Code points | Bytes | Pattern (the `x`s hold the code point's bits) |
|---|---|---|
| `U+0000`–`U+007F` (ASCII) | 1 | `0xxxxxxx` |
| `U+0080`–`U+07FF` | 2 | `110xxxxx 10xxxxxx` |
| `U+0800`–`U+FFFF` | 3 | `1110xxxx 10xxxxxx 10xxxxxx` |
| `U+10000`–`U+10FFFF` | 4 | `11110xxx 10xxxxxx 10xxxxxx 10xxxxxx` |

The start of each byte says what it is:

- `0...` is a whole ASCII character on its own.
- `110...`, `1110...` and `11110...` start a character, and the number of leading 1s says how many
  bytes it has.
- `10...` is a "continuation" byte in the middle of a character.

### Worked example: `é` (233)

233 needs the 2-byte row. In binary it's 11 bits: `00011101001`.

```
code point bits:        00011  101001
2-byte pattern:      110xxxxx 10xxxxxx
fill in the x's:     11000011 10101001
in hex:                 C3       A9
```

So `é` in UTF-8 is `C3 A9`.

### Worked example: `€` (8364, hex `20AC`)

8364 needs the 3-byte row. In binary it's 16 bits: `0010 0000 1010 1100`.

```
code point bits:          0010   000010   101100
3-byte pattern:       1110xxxx 10xxxxxx 10xxxxxx
fill in the x's:      11100010 10000010 10101100
in hex:                  E2       82       AC
```

So `€` in UTF-8 is `E2 82 AC`.

### Why UTF-8 is so popular

- **ASCII is unchanged.** A plain English file is byte-for-byte the same in ASCII and UTF-8, so
  old programs and files kept working.
- **No zero bytes inside text.** Every byte of a non-ASCII character is 128 or more. C programs,
  where a 0 byte means "end of string" ([chapter 3](03-pointers-strings-structs.md#c-strings-end-with-a-zero)),
  don't get confused.
- **You can always find your place.** Jump into the middle of UTF-8 text, skip any `10...` bytes,
  and you're at the start of a character.
- **No byte-order question** (see section 8).

> **So far:** UTF-8 uses 1–4 bytes. English costs 1 byte per letter, and the first bits of each
> byte say how the character is split.

## 8. UTF-16, step by step

UTF-16 works in **16-bit units** (2 bytes each), the same size as a Java `char`.

- **Code points up to `U+FFFF`**, which covers almost every character in everyday use, are stored
  as **one unit**, which is just the number itself. `€` (`U+20AC`) is the unit `20AC`.
- **Code points above `U+FFFF`** (emoji, rarer Chinese characters, historic scripts) are stored as
  **two units**, a **surrogate pair**. Unicode reserves the range `D800`–`DFFF` for these halves,
  so they can never be mistaken for real characters.

### Worked example: `😀` (`U+1F600`)

```
1. Subtract 0x10000:                  1F600 - 10000 = F600
2. Write it as 20 bits:               0000111101  1000000000
                                      (high 10)   (low 10)
3. High half: D800 + 0000111101  =  D800 + 3D  = D83D
4. Low half:  DC00 + 1000000000  =  DC00 + 200 = DE00
```

So `😀` in UTF-16 is the two units `D83D DE00`.

### Byte order: which byte comes first?

A 16-bit unit is 2 bytes, and computers disagree about which goes first:

- **Big-endian**: the "big end" first. `20AC` is stored as `20 AC`.
- **Little-endian**: the "little end" first. `20AC` is stored as `AC 20`.

Intel and ARM PCs, and therefore Windows, use **little-endian**. So `€` in a Windows UTF-16 string
is the bytes `AC 20`, and `😀` is `3D D8 00 DE`. The names "UTF-16LE" and "UTF-16BE" say which
order is used.

A file can start with a **BOM** (*byte order mark*), the character `U+FEFF`, to announce its
order: `FF FE` at the start means little-endian. You may see a BOM at the start of files saved
by Notepad. UTF-8 has no byte order problem, because its unit is a single byte.

> **So far:** UTF-16 uses one 16-bit unit for most characters and two (a surrogate pair) for the
> rest. Windows stores each unit little-endian, low byte first.

## 9. Side by side

Single characters (UTF-16 bytes as Windows stores them, little-endian):

| Character | Code point | UTF-8 bytes | UTF-8 size | UTF-16 bytes | UTF-16 size |
|---|---|---|---|---|---|
| `A` | `U+0041` | `41` | 1 | `41 00` | 2 |
| `é` | `U+00E9` | `C3 A9` | 2 | `E9 00` | 2 |
| `€` | `U+20AC` | `E2 82 AC` | 3 | `AC 20` | 2 |
| `中` | `U+4E2D` | `E4 B8 AD` | 3 | `2D 4E` | 2 |
| `😀` | `U+1F600` | `F0 9F 98 80` | 4 | `3D D8 00 DE` | 4 |

Whole strings:

| Text | Characters | UTF-8 bytes | UTF-16 units (bytes) |
|---|---|---|---|
| `Hi` | 2 | 2: `48 69` | 2 (4): `48 00 69 00` |
| `café` | 4 | 5: `63 61 66 C3 A9` | 4 (8): `63 00 61 00 66 00 E9 00` |
| `日本` | 2 | 6: `E6 97 A5 E6 9C AC` | 2 (4): `E5 65 2C 67` |
| `I ❤ 😀` | 5 | 10 | 6 (12) |

- English and most European text is **smaller in UTF-8**.
- Chinese and Japanese text is often **smaller in UTF-16** (2 bytes against 3).
- Neither one has "one unit per character" for every character.

## 10. Where you meet each one

The same string has a different "length" depending on what a language counts:

| Language | Strings are stored as | `"😀"` length | What `length` counts |
|---|---|---|---|
| Python 3 | code points (encoding hidden) | `len("😀")` → **1** | code points |
| Java | UTF-16 | `"😀".length()` → **2** | 16-bit `char`s |
| JavaScript | UTF-16 | `"😀".length` → **2** | 16-bit units |
| Rust | UTF-8 | `"😀".len()` → **4** | bytes |

- **Python** hides the encoding. A `str` is a list of code points. You only meet bytes when you
  call `.encode("utf-8")` (str → bytes) or `.decode("utf-8")` (bytes → str), for example when
  reading files or sockets.
- **Java** strings are UTF-16. A `char` is one 16-bit unit, not always one character. Use
  `s.codePointCount(0, s.length())` to count real characters, and `s.codePoints()` to loop over
  them. `"😀".codePointCount(0, 2)` is 1.
- **Rust** strings are UTF-8. `len()` is the size in **bytes** (`"€".len()` is 3), and
  `s.chars()` walks over code points (`"😀".chars().count()` is 1).
- **Windows** functions ending in `W` (for "wide"), like `GetComputerNameW`, take and return
  UTF-16. The older ones ending in `A` use the computer's code page from section 3.

## 11. Common mistakes

**1. Assuming length = number of characters.**

```java
"😀".length()          // 2, not 1
```

```rust
"café".len()           // 5, not 4: 'é' is 2 bytes in UTF-8
```

**2. Cutting a string in the middle of a character.**

```python
"€".encode("utf-8")[:2].decode("utf-8", errors="replace")   # '�'
```

Rust refuses outright: `&"€"[0..1]` stops the program with *"byte index 1 is not a char
boundary"*. Java's `"😀".substring(0, 1)` gives half a surrogate pair, which prints as `?` or
`�`.

**3. Decoding with the wrong encoding (mojibake).**

```python
"café".encode("utf-8").decode("cp1252")   # 'cafÃ©'
```

If you see `Ã©`, `â‚¬` or `â€™`, UTF-8 bytes were read as an old code page.

**4. Treating UTF-16 as a C string.**

`Hi` in UTF-16 is `48 00 69 00`. C code that expects one byte per character sees `48`, then
`00`, which in C means "end of string". It reads just `H`. In UTF-16, the end of a string is a
whole 16-bit zero (`00 00`).

**5. The replacement character `�` (`U+FFFD`).**

When a decoder meets bytes that aren't valid in its encoding, it can stop with an error or put `�`
in their place. If `�` shows up in text, something was decoded with the wrong encoding, or cut in
half, earlier on.

**Going further: what users call one character can be several code points.** `👍🏽` is two code
points, a thumbs-up and a skin-tone modifier, drawn as one picture. Accented letters can also be
written as a letter plus a separate accent. What a user calls "one character" is called a
*grapheme cluster*. You don't need it for DeskInfo, but now you know the word if you meet it.

## 12. How DeskInfo uses this

DeskInfo is written in Rust (UTF-8) and calls Windows (UTF-16), so every string is converted
when it crosses that border. The helpers are in [`engine/src/win.rs`](../../engine/src/win.rs):

| Helper | Direction | What it does |
|---|---|---|
| `to_hstring` | Rust → Windows | makes a UTF-16 copy, ending with a 16-bit zero |
| `string_from_utf16` | Windows → Rust | reads UTF-16 units up to the first zero, makes a UTF-8 `String` |
| `bytes_to_utf16` | raw bytes → UTF-16 | the registry hands back plain bytes; this pairs them up, low byte first |
| `take_com_string` | Windows → Rust | converts a string Windows allocated, then frees Windows' copy |

`string_from_utf16` uses Rust's `String::from_utf16_lossy`: if Windows ever returns a broken
surrogate pair, you get `�` instead of a crash.

[Chapter 3](03-pointers-strings-structs.md#windows-uses-utf-16-wide-strings) shows where these
are used and how the memory for them is handled.

## 13. Try it yourself

**1.** By hand, using the table in section 7: what are the UTF-8 bytes for `ñ` (`U+00F1`, 241)?

<details><summary>Answer</summary>

241 is `00011110001` in 11 bits. Split it 5 + 6: `00011` and `110001`. Fill in the pattern:
`11000011 10110001`, which is **`C3 B1`**. Check with `"ñ".encode("utf-8")`.

</details>

**2.** How many bytes is `naïve` in UTF-8? How many in UTF-16? What do Python's `len`, Java's
`length()` and Rust's `len()` return?

<details><summary>Answer</summary>

UTF-8: 6 bytes (`ï` takes 2). UTF-16: 5 units, 10 bytes. Python `len` → 5, Java `length()` → 5,
Rust `len()` → 6.

</details>

**3.** A web page shows `donâ€™t`. What went wrong?

<details><summary>Answer</summary>

The curly apostrophe `’` (`U+2019`) is `E2 80 99` in UTF-8. The page was read as Windows-1252,
where those three bytes mean `â`, `€` and `™`. The fix is to decode it as UTF-8.

</details>

**4.** Print your own name's bytes in both encodings and compare the sizes:

```python
name = "Zoë"
for enc in ("utf-8", "utf-16-le"):
    print(enc, name.encode(enc).hex(" "))
```

<details><summary>Answer for "Zoë"</summary>

`utf-8 5a 6f c3 ab` (4 bytes) and `utf-16-le 5a 00 6f 00 eb 00` (6 bytes).

</details>

## 14. Cheat sheet

- A **byte** is a number from 0 to 255, usually written as two hex digits.
- **Unicode** is one list giving every character a number, its **code point** (`€` = `U+20AC`).
- An **encoding** turns code points into bytes. **UTF-8** and **UTF-16** encode the same list.
- **UTF-8**: 1–4 bytes, and ASCII is unchanged. Used by files, the web, Linux and Rust.
- **UTF-16**: 2 bytes, or 4 for a **surrogate pair**. Used by Windows, Java and JavaScript, which
  bet on 16 bits before Unicode outgrew them.
- **"Length" depends on the language**: bytes (Rust), 16-bit units (Java, JavaScript) or code
  points (Python).
- Garbled text like `Ã©` means bytes were **decoded with the wrong encoding**.
