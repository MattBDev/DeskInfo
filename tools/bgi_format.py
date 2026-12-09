"""Low-level reader/writer for the BGInfo .bgi container.

A .bgi file is a flat stream of little-endian records that mirror the
registry values BGInfo keeps under HKCU\\Software\\Winternals\\BGInfo::

    u32  name_len          # byte length of name, including the trailing NUL
    char name[name_len]    # ANSI (system code page), NUL-terminated
    u32  reg_type          # REG_* value type, or a section marker (below)
    u32  data_len
    u8   data[data_len]

Nested registry subkeys are written as section markers with no data:
``reg_type == SECTION_START`` opens a section named ``name`` and a record
with ``reg_type == SECTION_END`` (name is an empty string) closes it.
"""
from __future__ import annotations

import codecs
import logging
import struct
from dataclasses import dataclass
from typing import Iterable, Iterator

log = logging.getLogger(__name__)


def _default_encoding() -> str:
    """BGInfo writes ANSI (the system code page). 'mbcs' is that code page on
    Windows; elsewhere fall back to cp1252, the code page of US/EU installs."""
    try:
        codecs.lookup("mbcs")
        return "mbcs"
    except LookupError:
        return "cp1252"


DEFAULT_ENCODING = _default_encoding()

REG_SZ = 1
REG_EXPAND_SZ = 2
REG_BINARY = 3
REG_DWORD = 4
REG_MULTI_SZ = 7
SECTION_START = 0x80008000
SECTION_END = 0x80008001

KNOWN_TYPES = {REG_SZ, REG_EXPAND_SZ, REG_BINARY, REG_DWORD, REG_MULTI_SZ,
               SECTION_START, SECTION_END}

_U32 = struct.Struct("<I")
#: Sanity cap so a corrupt length can't make us allocate gigabytes.
MAX_FIELD_LEN = 16 * 1024 * 1024


class BgiFormatError(ValueError):
    """Raised when a byte stream is not a well-formed .bgi file."""


@dataclass(frozen=True)
class Record:
    """One raw record. ``name`` is decoded, ``data`` is left as bytes."""

    name: str
    reg_type: int
    data: bytes = b""

    @property
    def is_section_start(self) -> bool:
        return self.reg_type == SECTION_START

    @property
    def is_section_end(self) -> bool:
        return self.reg_type == SECTION_END


def _u32(buf: bytes, off: int, what: str) -> int:
    if off + 4 > len(buf):
        raise BgiFormatError(f"truncated {what} at offset {off}")
    return _U32.unpack_from(buf, off)[0]


def read_records(buf: bytes, encoding: str = DEFAULT_ENCODING) -> Iterator[Record]:
    """Yield records from ``buf``; raise BgiFormatError on any malformation."""
    off = 0
    depth = 0
    while off < len(buf):
        start = off
        name_len = _u32(buf, off, "name length")
        off += 4
        if not 1 <= name_len <= 4096 or off + name_len > len(buf):
            raise BgiFormatError(f"bad name length {name_len} at offset {start}")
        raw_name = buf[off:off + name_len]
        if raw_name[-1:] != b"\0":
            raise BgiFormatError(f"name not NUL-terminated at offset {start}")
        name = raw_name[:-1].decode(encoding)
        off += name_len
        reg_type = _u32(buf, off, "type")
        data_len = _u32(buf, off + 4, "data length")
        off += 8
        if reg_type not in KNOWN_TYPES:
            raise BgiFormatError(
                f"unknown record type 0x{reg_type:08X} for {name!r} at offset {start}")
        if data_len > MAX_FIELD_LEN or off + data_len > len(buf):
            raise BgiFormatError(f"bad data length {data_len} for {name!r} at offset {start}")
        data = bytes(buf[off:off + data_len])
        off += data_len
        if reg_type == SECTION_START:
            depth += 1
        elif reg_type == SECTION_END:
            depth -= 1
            if depth < 0:
                raise BgiFormatError(f"unbalanced section end at offset {start}")
        log.debug("record %r type=%d len=%d @%d", name, reg_type, data_len, start)
        yield Record(name, reg_type, data)
    if depth:
        raise BgiFormatError(f"{depth} section(s) left open at end of file")


def write_records(records: Iterable[Record], encoding: str = DEFAULT_ENCODING) -> bytes:
    """Serialise records back to the exact on-disk layout."""
    out = bytearray()
    for rec in records:
        name = rec.name.encode(encoding) + b"\0"
        out += _U32.pack(len(name)) + name
        out += _U32.pack(rec.reg_type) + _U32.pack(len(rec.data)) + rec.data
    return bytes(out)
