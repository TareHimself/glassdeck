"""Builds an opkg .ipk: an ar archive of debian-binary, control.tar.gz and data.tar.gz, owned by root.

python device/build-ipk.py <package folder> -o <out.ipk> [--commit <commit>]
The folder holds control/ (control, plus preinst/postinst/prerm/postrm) and, optionally, data/ (the
files to install, laid out from /).

--commit is for glassdeck-bootstrap. It adds build.json: the build's ID, the commit, a digest of the
startup scripts, and the folder's versions.json. glassdeck_package::keyboard_build reads it.
"""

import argparse
import gzip
import hashlib
import io
import json
import tarfile
import time
from pathlib import Path

import package_guard

SCRIPTS = {"preinst", "postinst", "prerm", "postrm"}
USB_PACKET = 512
GLASSDECK = "data/usr/lib/glassdeck"
BUILD_FILE = f"{GLASSDECK}/build.json"
STARTUP = [f"{GLASSDECK}/{name}" for name in ("S04glassdeck-guard", "flux-weston-autolaunch.sh", "glassdeck-launch.sh")]
ID_LENGTH = 16


def is_script(path: Path) -> bool:
    """opkg scripts, .sh files and anything starting with #!, which need Unix line endings."""
    if path.name in SCRIPTS or path.suffix == ".sh":
        return True
    with path.open("rb") as f:
        return f.read(2) == b"#!"


def is_elf(path: Path) -> bool:
    with path.open("rb") as f:
        return f.read(4) == b"ELF"


def contents(path: Path) -> bytes:
    data = path.read_bytes()
    return data.replace(b"\r\n", b"\n") if is_script(path) else data


def digest(package: Path, names: list[str]) -> str:
    """glassdeck_setup::update makes the same one from a package, to check its ID."""
    sha = hashlib.sha256()
    for name in sorted(names):
        data = contents(package / name)
        sha.update(f"{name}\0{len(data)}\0".encode())
        sha.update(data)
    return sha.hexdigest()[:ID_LENGTH]


def add_build(package: Path, commit: str) -> None:
    build = package / BUILD_FILE
    build.unlink(missing_ok=True)
    files = [p for folder in ("control", "data") for p in (package / folder).rglob("*") if p.is_file()]
    info = {
        "id": digest(package, [p.relative_to(package).as_posix() for p in files]),
        "commit": commit,
        "startup": digest(package, STARTUP),
        "versions": json.loads((package / "versions.json").read_text(encoding="utf-8")),
    }
    build.write_text(json.dumps(info) + "\n", encoding="utf-8", newline="\n")
    print(f"Build {info['id']} ({commit})")


def ar_member(name: str, payload: bytes, mtime: int) -> bytes:
    header = f"{name:<16}{mtime:<12}{0:<6}{0:<6}{0o100644:<8o}{len(payload):<10}`\n".encode("ascii")
    assert len(header) == 60, f"ar header for {name} is {len(header)} bytes"
    return header + payload + (b"\n" if len(payload) % 2 else b"")


def stalls_upload(name: str, size: int) -> bool:
    """Uploading a whole number of 16 KiB stalls the stock bridge. `bridge::install` checks this too."""
    path_and_package = len(f"/home/root/{name}\0".encode()) + size
    packets = 1 + -(-path_and_package // USB_PACKET)
    return packets * USB_PACKET % (16 * 1024) == 0


def tar_gz(folder: Path | None, mtime: int, name: str = "") -> bytes:
    """`name` goes in the gzip header, where readers skip it."""
    buffer = io.BytesIO()
    with (
        gzip.GzipFile(filename=name, fileobj=buffer, mode="wb", mtime=mtime) as gz,
        tarfile.open(fileobj=gz, mode="w") as tar,
    ):
        paths = sorted(folder.rglob("*")) if folder and folder.is_dir() else []
        for path in paths:
            info = tar.gettarinfo(str(path), arcname=f"./{path.relative_to(folder).as_posix()}")
            info.uid = info.gid = 0
            info.uname = info.gname = "root"
            info.mtime = mtime
            # Windows has no Unix modes: it would make everything world-writable (even /usr) and no file executable.
            script = path.is_file() and is_script(path)
            if path.is_dir() or script or is_elf(path) or path.parent.name in {"bin", "init.d"}:
                info.mode = 0o755
            else:
                info.mode = 0o644
            if path.is_file():
                data = contents(path)
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))
            else:
                tar.addfile(info)
    return buffer.getvalue()


def main() -> None:
    parser = argparse.ArgumentParser(description="Build an opkg .ipk package")
    parser.add_argument("package", type=Path, help="folder with control/ and optionally data/")
    parser.add_argument("-o", "--output", type=Path, required=True)
    parser.add_argument("--commit", help="add build.json, with this as the commit it's from")
    args = parser.parse_args()
    control = args.package / "control"
    if not (control / "control").is_file():
        raise SystemExit(f"{control / 'control'} is missing")
    if problems := package_guard.problems(args.package):
        raise SystemExit("This package could break the keyboard, so it wasn't built:\n" + "\n".join(problems))
    if args.commit:
        add_build(args.package, args.commit)
    mtime = int(time.time())
    start = b"!<arch>\n" + ar_member("debian-binary", b"2.0\n", mtime)
    data = ar_member("data.tar.gz", tar_gz(args.package / "data", mtime), mtime)
    ipk = start + ar_member("control.tar.gz", tar_gz(control, mtime), mtime) + data
    if stalls_upload(args.output.name, len(ipk)):
        padded = tar_gz(control, mtime, name="x" * USB_PACKET)
        ipk = start + ar_member("control.tar.gz", padded, mtime) + data
        assert not stalls_upload(args.output.name, len(ipk)), "padding didn't change the upload's size"
        print(f"Padded {args.output.name}: its upload would have stalled the keyboard's bridge")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(ipk)
    print(f"Built {args.output} ({len(ipk)} bytes)")


if __name__ == "__main__":
    main()
