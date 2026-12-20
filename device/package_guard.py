"""Refuses a keyboard package that could break the keyboard. build-ipk.py runs it on every package.

A package's scripts run as root on the keyboard, so this looks for the mistakes we can't undo: writing
to partitions, memory, the GPU's settings or garfield. It reads scripts line by line, so it catches
mistakes, not someone hiding what a script does.
"""

import re
from pathlib import Path

OUR_FOLDERS = ("glassdeck", "murrine-test", "display-test")

PARTITIONS = r"/dev/(?:mmcblk|block/|disk/|mtd|rkflash)"
GPU_SETTINGS = r"/sys/(?:class/(?:devfreq|regulator|misc/mali)|kernel/debug/(?:mali|regulator|clk)|module/\S*(?:mali|kbase)|devices/\S*(?:gpu|mali))"
GARFIELD = r"/usr/lib/garf(?:ield|unkel)"
PROTECTED = rf"(?:{PARTITIONS}|{GPU_SETTINGS}|{GARFIELD})"
CHANGES = r"(?:rm|mv|cp|ln|tee|sed\s+-i|chmod|chown|truncate|install|touch|wipefs|blkdiscard|shred)"

SCRIPT_RULES = [
    (re.compile(r"\b(?:devmem2?|mkfs(?:\.\w+)?|fdisk|sfdisk|sgdisk|parted|flash_erase|flashcp|wipefs|blkdiscard)\b|/dev/k?mem\b"), "writes to memory or partitions"),
    (re.compile(r"\bof="), "writes a file with dd, which could be a partition"),
    (re.compile(r"\bjob_fault\b"), "reads the GPU's job_fault, which blocks and holds up other programs"),
    (re.compile(rf">\s*[\"']?{PROTECTED}"), "writes to a partition, a GPU setting or garfield"),
    (re.compile(rf"\b{CHANGES}\b[^|;&]*{PROTECTED}"), "changes a partition, a GPU setting or garfield"),
]
PROGRAM_STRINGS = (b"/dev/mmcblk", b"/dev/block/", b"/dev/mem", b"/dev/kmem", b"job_fault", b"/usr/lib/garfield", b"/sys/class/regulator")


def script_problems(name: str, text: str) -> list[str]:
    problems = []
    for number, line in enumerate(text.splitlines(), 1):
        if line.lstrip().startswith("#"):
            continue
        problems += [f"{name}:{number} {why}: {line.strip()}" for rule, why in SCRIPT_RULES if rule.search(line)]
    return problems


def program_problems(name: str, data: bytes) -> list[str]:
    return [f"{name} has {found.decode()} in it, which no program of ours should use" for found in PROGRAM_STRINGS if found in data]


def place_problems(data: Path) -> list[str]:
    """Files go in our own folders; a script puts anything else in place, where these rules read it."""
    files = [p.relative_to(data) for p in data.rglob("*") if not p.is_dir()]
    return [f"/{f.as_posix()} isn't in one of our folders in /usr/lib" for f in files if f.parts[:2] != ("usr", "lib") or len(f.parts) < 4 or f.parts[2] not in OUR_FOLDERS]


def problems(package: Path) -> list[str]:
    found = place_problems(package / "data")
    for path in sorted(p for folder in ("control", "data") for p in (package / folder).rglob("*") if p.is_file()):
        name = path.relative_to(package).as_posix()
        data = path.read_bytes()
        if data.startswith(b"\x7fELF"):
            found += program_problems(name, data)
        elif data.startswith(b"#!") or path.suffix == ".sh":
            found += script_problems(name, data.decode("utf-8", errors="replace"))
    return found
