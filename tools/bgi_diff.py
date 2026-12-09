"""Record-level diff between two BGInfo .bgi files.

Usage: python -I tools/bgi_diff.py BASE.bgi OTHER.bgi [OTHER2.bgi ...]

Prints every record whose value differs from BASE (or is added/removed),
keyed by its path (``Section/Name``) so nested sections diff cleanly.
"""
from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from bgi_format import read_records  # noqa: E402


def _flatten(path: Path) -> dict[str, tuple[int, bytes]]:
    """Map 'Section/Name' -> (reg_type, data) for every value record."""
    out: dict[str, tuple[int, bytes]] = {}
    stack: list[str] = []
    for rec in read_records(path.read_bytes()):
        if rec.is_section_start:
            stack.append(rec.name)
        elif rec.is_section_end:
            stack.pop()
        else:
            out["/".join([*stack, rec.name])] = (rec.reg_type, rec.data)
    return out


def _show(reg_type: int, data: bytes) -> str:
    if reg_type == 4 and len(data) == 4:
        v = int.from_bytes(data, "little")
        return f"DWORD {v} (0x{v:08X})"
    if reg_type in (1, 2, 7):
        return repr(data.decode("cp1252", "replace"))[:300]
    return data.hex(" ")[:300]


def main(argv: list[str]) -> int:
    if len(argv) < 3:
        print(__doc__)
        return 2
    base = _flatten(Path(argv[1]))
    for other_name in argv[2:]:
        other = _flatten(Path(other_name))
        print(f"=== {Path(other_name).name}")
        for key in sorted(base.keys() | other.keys()):
            a, b = base.get(key), other.get(key)
            if a == b:
                continue
            if a is None:
                print(f"  + {key}: {_show(*b)}")
            elif b is None:
                print(f"  - {key}: {_show(*a)}")
            else:
                print(f"  ~ {key}: {_show(*a)}  ->  {_show(*b)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
