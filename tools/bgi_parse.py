"""Reference parser/writer for BGInfo .bgi configuration files.

Turns the raw record stream (see ``bgi_format``) into a typed, JSON-friendly
model and back. Written against BGInfo 4.34; see docs/bgi-format.md.

Usage::

    python -I tools/bgi_parse.py FILE.bgi            # print JSON
    python -I tools/bgi_parse.py FILE.bgi --check    # also verify round trip

Design: every known top-level value has a small ``Codec`` (Strategy pattern)
that converts raw record bytes <-> a JSON value. The codec table is the single
place that documents the mapping, and both directions share it. Values BGInfo
may write but this module does not understand are kept verbatim in
``extra`` so a parse -> edit -> write cycle never loses data.
"""
from __future__ import annotations

import argparse
import base64
import json
import logging
import re
import sys
from abc import ABC, abstractmethod
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
from bgi_format import (  # noqa: E402
    DEFAULT_ENCODING, REG_DWORD, REG_SZ, SECTION_END, SECTION_START,
    BgiFormatError, Record, read_records, write_records,
)

log = logging.getLogger("bgi")

TWIPS_PER_INCH = 1440

# --- enum tables (values are BGInfo's own; several are dialog control IDs) ---

#: ``Position``: the ID of the radio button picked in Position > Locate on screen.
POSITIONS = {
    1019: "top-left", 1020: "top-right", 1021: "bottom-left", 1022: "bottom-right",
    1026: "top-center", 1027: "middle-left", 1028: "center",
    1029: "middle-right", 1030: "bottom-center",
}
#: ``Monitor``: radio button ID in Multiple Monitor Configuration.
MONITORS = {1115: "primary", 1116: "all"}
#: ``WallpaperPos``: index into the Background > Wallpaper Position dropdown.
WALLPAPER_POSITIONS = ["none", "center", "tile", "stretch", "fit", "fill", "span"]
#: ``UserScreen`` / ``LogonScreen`` / ``TerminalScreen``: Desktops dropdown index.
DESKTOP_MODES = ["unchanged", "update", "none"]
#: ``MaxColorBits``: Bitmap menu. 0 = match display.
COLOR_DEPTHS = {0: "match-display", 8: "256-colors", 16: "high-color-16", 24: "true-color-24"}
#: First character of a custom field value -> field kind.
CUSTOM_FIELD_KINDS = {
    "0": "registry", "1": "file-version", "2": "file-contents", "3": "environment",
    "4": "vbscript", "5": "file-timestamp", "6": "wmi",
}
_KIND_CODES = {v: k for k, v in CUSTOM_FIELD_KINDS.items()}
_REG64 = re.compile(r"^(HKEY_[A-Z_]+?)64\\", re.IGNORECASE)


class BgiValueError(BgiFormatError):
    """A record decoded fine but its value is outside the known domain."""


# --------------------------------------------------------------------------
# Codecs (Strategy): raw record bytes <-> JSON value
# --------------------------------------------------------------------------
class Codec(ABC):
    """Converts one record's data to a JSON value and back."""

    reg_type: int = REG_SZ

    @abstractmethod
    def decode(self, data: bytes, ctx: "_Ctx") -> Any: ...

    @abstractmethod
    def encode(self, value: Any, ctx: "_Ctx") -> bytes: ...


@dataclass
class _Ctx:
    encoding: str = DEFAULT_ENCODING
    strict: bool = False


def _dword(data: bytes) -> int:
    if len(data) != 4:
        raise BgiFormatError(f"DWORD value has {len(data)} bytes, expected 4")
    return int.from_bytes(data, "little")


class DwordCodec(Codec):
    reg_type = REG_DWORD

    def decode(self, data, ctx):
        return _dword(data)

    def encode(self, value, ctx):
        return int(value).to_bytes(4, "little")


class BoolCodec(DwordCodec):
    """DWORD 0/1. ``invert`` for flags whose UI wording is the opposite."""

    def __init__(self, invert: bool = False):
        self.invert = invert

    def decode(self, data, ctx):
        return bool(_dword(data)) != self.invert

    def encode(self, value, ctx):
        return int(bool(value) != self.invert).to_bytes(4, "little")


class EnumCodec(DwordCodec):
    """DWORD mapped through a table; unknown values survive as plain ints."""

    def __init__(self, table: dict[int, str] | list[str], name: str):
        self.table = dict(enumerate(table)) if isinstance(table, list) else table
        self.reverse = {v: k for k, v in self.table.items()}
        self.name = name

    def decode(self, data, ctx):
        raw = _dword(data)
        if raw in self.table:
            return self.table[raw]
        msg = f"unknown {self.name} value {raw}"
        if ctx.strict:
            raise BgiValueError(msg)
        log.warning("%s; keeping it as a raw integer", msg)
        return raw

    def encode(self, value, ctx):
        if isinstance(value, int):
            return value.to_bytes(4, "little")
        try:
            return self.reverse[value].to_bytes(4, "little")
        except KeyError:
            raise BgiValueError(f"unknown {self.name} {value!r}; "
                                f"expected one of {sorted(self.reverse)}") from None


class ColorCodec(DwordCodec):
    """Win32 COLORREF 0x00BBGGRR <-> '#RRGGBB'."""

    def decode(self, data, ctx):
        v = _dword(data)
        return f"#{v & 0xFF:02X}{(v >> 8) & 0xFF:02X}{(v >> 16) & 0xFF:02X}"

    def encode(self, value, ctx):
        m = re.fullmatch(r"#?([0-9A-Fa-f]{2})([0-9A-Fa-f]{2})([0-9A-Fa-f]{2})", value)
        if not m:
            raise BgiValueError(f"bad colour {value!r}; expected #RRGGBB")
        r, g, b = (int(x, 16) for x in m.groups())
        return (r | g << 8 | b << 16).to_bytes(4, "little")


class StringCodec(Codec):
    """REG_SZ. BGInfo NUL-terminates; the layout RTF gets two NULs."""

    def __init__(self, nuls: int = 1):
        self.nuls = nuls

    def decode(self, data, ctx):
        return data.rstrip(b"\0").decode(ctx.encoding)

    def encode(self, value, ctx):
        return value.encode(ctx.encoding) + b"\0" * self.nuls


class FlagStringCodec(Codec):
    """``DatabaseMRU``: a REG_SZ holding one raw byte (0/1) then a NUL."""

    def decode(self, data, ctx):
        if len(data) < 1:
            raise BgiFormatError("empty DatabaseMRU value")
        return bool(data[0])

    def encode(self, value, ctx):
        return bytes([int(bool(value)), 0])


# --------------------------------------------------------------------------
# Field table: record name -> (JSON path, codec). Order = BGInfo's write order.
# --------------------------------------------------------------------------
FIELDS: list[tuple[str, tuple[str, ...], Codec]] = [
    ("Background", ("background", "color"), ColorCodec()),
    ("Position", ("position", "anchor"), EnumCodec(POSITIONS, "Position")),
    ("Monitor", ("position", "monitor"), EnumCodec(MONITORS, "Monitor")),
    ("TaskbarAdjust", ("position", "compensate_for_taskbar"), BoolCodec()),
    ("TextWidth2", ("position", "line_width_twips"), DwordCodec()),
    ("OutputFile", ("bitmap", "output_file"), StringCodec()),
    ("Database", ("database", "path"), StringCodec()),
    ("DatabaseMRU", ("database", "most_recent_only"), FlagStringCodec()),
    ("Wallpaper", ("background", "wallpaper"), StringCodec()),
    ("WallpaperPos", ("background", "wallpaper_position"),
     EnumCodec(WALLPAPER_POSITIONS, "WallpaperPos")),
    ("WallpaperUser", ("background", "copy_user_settings"), BoolCodec()),
    ("MaxColorBits", ("bitmap", "color_depth"), EnumCodec(COLOR_DEPTHS, "MaxColorBits")),
    ("ErrorNotify", ("desktops", "error_on_logon_desktop_failure"), BoolCodec()),
    ("UserScreen", ("desktops", "user"), EnumCodec(DESKTOP_MODES, "UserScreen")),
    ("LogonScreen", ("desktops", "logon_console"), EnumCodec(DESKTOP_MODES, "LogonScreen")),
    ("TerminalScreen", ("desktops", "logon_remote"), EnumCodec(DESKTOP_MODES, "TerminalScreen")),
    ("OpaqueTextBox", ("background", "wallpaper_visible_behind_text"), BoolCodec(invert=True)),
    ("RTF", ("layout", "rtf"), StringCodec(nuls=2)),
]
_BY_NAME = {name: (path, codec) for name, path, codec in FIELDS}
USER_FIELDS_SECTION = "UserFields"


# --------------------------------------------------------------------------
# Layout helpers
# --------------------------------------------------------------------------
_FIELD_REF = re.compile(r"\\protect\s?<([^<>]+)>\\protect0")


def layout_fields(rtf: str) -> list[str]:
    """Field names referenced by the layout, in order (duplicates kept)."""
    return _FIELD_REF.findall(rtf)


def rtf_to_text(rtf: str) -> str:
    """Very small RTF -> plain text converter, enough to preview a layout.

    Drops destination groups ({\\fonttbl..}, {\\colortbl..}, {\\*..}), maps
    \\par -> newline and \\tab -> tab, decodes \\'hh and \\uN escapes.
    It is not a general RTF reader: the deskinfo app should use a real one.
    """
    out: list[str] = []
    skip_depth: list[int] = []
    depth = 0
    i = 0
    n = len(rtf)
    while i < n:
        c = rtf[i]
        if c == "{":
            depth += 1
            m = re.match(r"\{\\(\*|fonttbl|colortbl|stylesheet|info)", rtf[i:])
            if m and not skip_depth:
                skip_depth.append(depth)
            i += 1
        elif c == "}":
            if skip_depth and skip_depth[-1] == depth:
                skip_depth.pop()
            depth -= 1
            i += 1
        elif c == "\\":
            m = re.match(r"\\('([0-9a-fA-F]{2})|u(-?\d+)\??|([a-zA-Z]+)(-?\d+)? ?|(.))", rtf[i:])
            if not m:
                i += 1
                continue
            i += m.end()
            if skip_depth:
                continue
            if m.group(2):
                out.append(bytes([int(m.group(2), 16)]).decode("cp1252", "replace"))
            elif m.group(3):
                out.append(chr(int(m.group(3)) & 0xFFFF))
            elif m.group(4) == "par":
                out.append("\n")
            elif m.group(4) == "tab":
                out.append("\t")
            elif m.group(5) in ("\\", "{", "}"):
                out.append(m.group(5))
        elif c in "\r\n":
            i += 1
        else:
            if not skip_depth:
                out.append(c)
            i += 1
    return "".join(out).rstrip("\n") + "\n"


# --------------------------------------------------------------------------
# Public API
# --------------------------------------------------------------------------
@dataclass
class BgiConfig:
    """Typed view of a .bgi file. ``to_dict`` gives the JSON shape."""

    values: dict[str, Any] = field(default_factory=dict)
    custom_fields: list[dict[str, Any]] = field(default_factory=list)
    #: Records not in FIELDS, kept verbatim: {name, reg_type, data_b64}.
    extra: list[dict[str, Any]] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {}
        for name, path, _ in FIELDS:
            if name in self.values:
                section, key = path
                out.setdefault(section, {})[key] = self.values[name]
        pos = out.get("position", {})
        if "line_width_twips" in pos:
            pos["line_width_inches"] = pos["line_width_twips"] / TWIPS_PER_INCH
        layout = out.get("layout", {})
        if "rtf" in layout:
            layout["fields"] = layout_fields(layout["rtf"])
            layout["text"] = rtf_to_text(layout["rtf"])
        out["custom_fields"] = self.custom_fields
        if self.extra:
            out["extra"] = self.extra
        return out

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "BgiConfig":
        """Inverse of to_dict. Derived keys (fields, text, inches) are ignored."""
        cfg = cls(custom_fields=list(data.get("custom_fields", [])),
                  extra=list(data.get("extra", [])))
        for name, (section, key), _ in FIELDS:
            if key in data.get(section, {}):
                cfg.values[name] = data[section][key]
        return cfg


def _decode_custom_field(name: str, raw: str) -> dict[str, Any]:
    if not raw or raw[0] not in CUSTOM_FIELD_KINDS:
        raise BgiValueError(f"custom field {name!r} has unknown kind code {raw[:1]!r}")
    kind, path = CUSTOM_FIELD_KINDS[raw[0]], raw[1:]
    entry: dict[str, Any] = {"name": name, "kind": kind, "path": path}
    if kind == "registry":
        m = _REG64.match(path)
        entry["registry_64bit"] = bool(m)
        if m:
            entry["path"] = m.group(1) + path[m.end() - 1:]
    return entry


def _encode_custom_field(entry: dict[str, Any]) -> str:
    try:
        code = _KIND_CODES[entry["kind"]]
    except KeyError:
        raise BgiValueError(f"unknown custom field kind {entry.get('kind')!r}") from None
    path = entry["path"]
    if entry.get("kind") == "registry" and entry.get("registry_64bit"):
        hive, sep, rest = path.partition("\\")
        path = f"{hive}64{sep}{rest}"
    return code + path


def parse(buf: bytes, *, strict: bool = False,
          encoding: str = DEFAULT_ENCODING) -> BgiConfig:
    """Parse .bgi bytes. ``strict`` turns unknown enum values into errors."""
    ctx = _Ctx(encoding, strict)
    cfg = BgiConfig()
    section: str | None = None
    for rec in read_records(buf, encoding):
        if rec.is_section_start:
            if section is not None:
                raise BgiFormatError(f"nested section {rec.name!r} inside {section!r}")
            section = rec.name
            if section != USER_FIELDS_SECTION:
                log.warning("unknown section %r; its values go to 'extra'", section)
            continue
        if rec.is_section_end:
            section = None
            continue
        if section == USER_FIELDS_SECTION:
            if rec.reg_type != REG_SZ:
                raise BgiFormatError(f"custom field {rec.name!r} has type {rec.reg_type}")
            cfg.custom_fields.append(
                _decode_custom_field(rec.name, rec.data.rstrip(b"\0").decode(encoding)))
        elif section is None and rec.name in _BY_NAME:
            _, codec = _BY_NAME[rec.name]
            if rec.reg_type != codec.reg_type:
                raise BgiFormatError(
                    f"{rec.name} has type {rec.reg_type}, expected {codec.reg_type}")
            cfg.values[rec.name] = codec.decode(rec.data, ctx)
        else:
            log.info("keeping unrecognised value %r (section %r) verbatim", rec.name, section)
            cfg.extra.append({"section": section, "name": rec.name, "reg_type": rec.reg_type,
                              "data_b64": base64.b64encode(rec.data).decode()})
    return cfg


def serialize(cfg: BgiConfig, *, encoding: str = DEFAULT_ENCODING) -> bytes:
    """Write ``cfg`` in BGInfo's own record order (top-level, then UserFields)."""
    ctx = _Ctx(encoding)
    records: list[Record] = []
    for name, _, codec in FIELDS:
        if name in cfg.values:
            records.append(Record(name, codec.reg_type, codec.encode(cfg.values[name], ctx)))
    top_extra = [e for e in cfg.extra if e.get("section") is None]
    sect_extra = [e for e in cfg.extra if e.get("section") == USER_FIELDS_SECTION]
    for e in top_extra:
        records.append(Record(e["name"], e["reg_type"], base64.b64decode(e["data_b64"])))
    records.append(Record(USER_FIELDS_SECTION, SECTION_START))
    for entry in cfg.custom_fields:
        records.append(Record(entry["name"], REG_SZ,
                              _encode_custom_field(entry).encode(encoding) + b"\0"))
    for e in sect_extra:
        records.append(Record(e["name"], e["reg_type"], base64.b64decode(e["data_b64"])))
    records.append(Record("", SECTION_END))
    other = [e for e in cfg.extra if e.get("section") not in (None, USER_FIELDS_SECTION)]
    if other:
        raise BgiValueError("writing values from unknown sections is not supported: "
                            + ", ".join(sorted({str(e['section']) for e in other})))
    return write_records(records, encoding)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("file", type=Path)
    ap.add_argument("--strict", action="store_true", help="fail on unknown enum values")
    ap.add_argument("--check", action="store_true", help="verify byte-exact round trip")
    ap.add_argument("-v", "--verbose", action="store_true")
    args = ap.parse_args(argv)
    logging.basicConfig(level=logging.DEBUG if args.verbose else logging.WARNING,
                        format="%(levelname)s %(name)s: %(message)s")
    raw = args.file.read_bytes()
    try:
        cfg = parse(raw, strict=args.strict)
    except BgiFormatError as exc:
        log.error("%s: %s", args.file, exc)
        return 1
    print(json.dumps(cfg.to_dict(), indent=2))
    if args.check:
        again = serialize(BgiConfig.from_dict(cfg.to_dict()))
        if again != raw:
            log.error("round trip differs (%d vs %d bytes)", len(again), len(raw))
            return 1
        print("round trip: byte-identical", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
