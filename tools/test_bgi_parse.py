"""Tests for the .bgi reader/writer against real BGInfo 4.34 samples.

Run from the repo root:  python -I -m unittest discover -s tools -v
Each sample changed one setting from the one before it in BGInfo's GUI;
EXPECTED pins the decoded value of that setting.
"""
from __future__ import annotations

import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from bgi_format import (  # noqa: E402
    REG_DWORD, BgiFormatError, Record, read_records, write_records,
)
from bgi_parse import (  # noqa: E402
    BgiConfig, BgiValueError, parse, rtf_to_text, serialize,
)

SAMPLES = HERE.parent / "samples"

#: sample file -> {(section, key): expected value}
EXPECTED: dict[str, dict[tuple[str, str], object]] = {
    "00-default.bgi": {
        ("background", "color"): "#000000",
        ("background", "copy_user_settings"): True,
        ("position", "anchor"): "bottom-right",
        ("position", "monitor"): "all",
        ("position", "compensate_for_taskbar"): True,
        ("position", "line_width_twips"): 22 * 1440,
        ("bitmap", "output_file"): r"%Temp%\BGInfo.bmp",
        ("bitmap", "color_depth"): "match-display",
        ("database", "path"): "",
        ("database", "most_recent_only"): False,
        ("desktops", "user"): "update",
        ("desktops", "logon_console"): "unchanged",
        ("desktops", "logon_remote"): "unchanged",
        ("background", "wallpaper_visible_behind_text"): True,
    },
    "01-bg-custom-xpblue.bgi": {("background", "color"): "#004E98",
                                ("background", "copy_user_settings"): False},
    "02-wallpaper-span.bgi": {("background", "wallpaper_position"): "span",
                              ("background", "wallpaper"):
                                  r"C:\Windows\Web\Wallpaper\Windows\img0.jpg"},
    "03-wallpaper-fill-notbehind.bgi": {
        ("background", "wallpaper_position"): "fill",
        ("background", "wallpaper_visible_behind_text"): False},
    "04-pos-top-left.bgi": {("position", "anchor"): "top-left"},
    "04-pos-top-center.bgi": {("position", "anchor"): "top-center"},
    "04-pos-top-right.bgi": {("position", "anchor"): "top-right"},
    "04-pos-middle-left.bgi": {("position", "anchor"): "middle-left"},
    "04-pos-center.bgi": {("position", "anchor"): "center"},
    "04-pos-middle-right.bgi": {("position", "anchor"): "middle-right"},
    "04-pos-bottom-left.bgi": {("position", "anchor"): "bottom-left"},
    "04-pos-bottom-center.bgi": {("position", "anchor"): "bottom-center"},
    "06-notaskbar-width10_5.bgi": {("position", "compensate_for_taskbar"): False,
                                   ("position", "line_width_inches"): 10.5},
    "07-monitor-primary.bgi": {("position", "monitor"): "primary"},
    "08-desktops.bgi": {("desktops", "user"): "none",
                        ("desktops", "logon_console"): "update",
                        ("desktops", "logon_remote"): "none",
                        ("desktops", "error_on_logon_desktop_failure"): True},
    "09-bits-256.bgi": {("bitmap", "color_depth"): "256-colors"},
    "10-bits-16.bgi": {("bitmap", "color_depth"): "high-color-16"},
    "11-bits-24.bgi": {("bitmap", "color_depth"): "true-color-24"},
    "12-output-appdata.bgi": {("bitmap", "output_file"):
        r"%USERPROFILE%\Local Settings\Application Data\Sysinternals\BGInfo\BGInfo.bmp"},
    "13-database-mdb-latest.bgi": {("database", "most_recent_only"): True},
    "15-layout-centred-italic20.bgi": {("layout", "fields"): ["CF WMI"]},
}


def _load(name: str) -> bytes:
    return (SAMPLES / name).read_bytes()


class SampleTests(unittest.TestCase):
    def test_all_samples_present(self):
        names = {p.name for p in SAMPLES.glob("*.bgi")}
        self.assertTrue(set(EXPECTED) <= names, set(EXPECTED) - names)

    def test_expected_values(self):
        for name, checks in EXPECTED.items():
            d = parse(_load(name), strict=True).to_dict()
            for (section, key), want in checks.items():
                with self.subTest(sample=name, key=f"{section}.{key}"):
                    self.assertEqual(d[section][key], want)

    def test_byte_exact_round_trip(self):
        for path in sorted(SAMPLES.glob("*.bgi")):
            with self.subTest(sample=path.name):
                raw = path.read_bytes()
                cfg = parse(raw, strict=True)
                self.assertEqual(serialize(BgiConfig.from_dict(cfg.to_dict())), raw)

    def test_custom_fields(self):
        fields = {f["name"]: f for f in parse(_load("14-custom-fields.bgi")).custom_fields}
        kinds = {n: f["kind"] for n, f in fields.items()}
        self.assertEqual(kinds, {
            "CF Env": "environment", "CF FileBody": "file-contents",
            "CF FileTime": "file-timestamp", "CF FileVer": "file-version",
            "CF Reg": "registry", "CF Reg64": "registry",
            "CF Script": "vbscript", "CF WMI": "wmi"})
        self.assertTrue(fields["CF Reg64"]["registry_64bit"])
        self.assertFalse(fields["CF Reg"]["registry_64bit"])
        self.assertTrue(fields["CF Reg64"]["path"].startswith("HKEY_LOCAL_MACHINE\\SOFTWARE"))
        self.assertEqual(fields["CF WMI"]["path"], "SELECT Caption FROM Win32_OperatingSystem")

    def test_layout_text(self):
        text = parse(_load("00-default.bgi")).to_dict()["layout"]["text"]
        self.assertTrue(text.startswith("Boot Time:\t<Boot Time>\nCPU:\t<CPU>\n"))


class WriterTests(unittest.TestCase):
    def test_edit_then_write(self):
        d = parse(_load("00-default.bgi")).to_dict()
        d["background"]["color"] = "#123456"
        d["position"]["anchor"] = "center"
        d["custom_fields"] = [{"name": "X", "kind": "registry", "registry_64bit": True,
                               "path": r"HKEY_LOCAL_MACHINE\SOFTWARE\A\B"}]
        raw = serialize(BgiConfig.from_dict(d))
        again = parse(raw, strict=True)
        self.assertEqual(again.values["Background"], "#123456")
        self.assertEqual(again.values["Position"], "center")
        self.assertEqual(again.custom_fields[0]["path"], r"HKEY_LOCAL_MACHINE\SOFTWARE\A\B")
        self.assertIn(b"0HKEY_LOCAL_MACHINE64\\SOFTWARE\\A\\B\0", raw)

    def test_unknown_values_are_preserved(self):
        recs = list(read_records(_load("00-default.bgi")))
        recs.insert(1, Record("TextCenter", REG_DWORD, (7).to_bytes(4, "little")))
        raw = write_records(recs)
        cfg = parse(raw)
        self.assertEqual(cfg.extra[0]["name"], "TextCenter")
        reparsed = parse(serialize(cfg))
        self.assertEqual(reparsed.extra, cfg.extra)

    def test_bad_enum_rejected_on_write(self):
        d = parse(_load("00-default.bgi")).to_dict()
        d["position"]["anchor"] = "upper-left"
        with self.assertRaises(BgiValueError):
            serialize(BgiConfig.from_dict(d))


class MalformedInputTests(unittest.TestCase):
    def test_truncated(self):
        with self.assertRaises(BgiFormatError):
            list(read_records(_load("00-default.bgi")[:-3]))

    def test_unknown_record_type(self):
        raw = write_records([Record("X", 9, b"")])
        with self.assertRaises(BgiFormatError):
            list(read_records(raw))

    def test_unknown_enum_strict(self):
        recs = [Record("Position", REG_DWORD, (1023).to_bytes(4, "little"))]
        with self.assertRaises(BgiValueError):
            parse(write_records(recs), strict=True)
        self.assertEqual(parse(write_records(recs)).values["Position"], 1023)


class RtfTextTests(unittest.TestCase):
    def test_escapes(self):
        self.assertEqual(rtf_to_text(r"{\rtf1{\fonttbl{\f0 Arial;}}a\'e9\tab b\par}"),
                         "a\u00e9\tb\n")


if __name__ == "__main__":
    unittest.main()
