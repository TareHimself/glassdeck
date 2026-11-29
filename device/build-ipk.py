"""Builds an opkg .ipk: an ar archive of debian-binary, control.tar.gz and data.tar.gz, owned by root.

python device/build-ipk.py <package folder> -o <out.ipk>
The folder holds control/ (control, plus preinst/postinst/prerm/postrm) and, optionally, data/ (the
files to install, laid out from /).
"""

import argparse
import gzip
import io
import tarfile
import time
from pathlib import Path

SCRIPTS = {"preinst", "postinst", "prerm", "postrm"}
USB_PACKET = 512


def is_script(path: Path) -> bool:
    """opkg scripts, .sh files and anything starting with #!, which need Unix line endings."""
    if path.name in SCRIPTS or path.suffix == ".sh":
        return True
    with path.open("rb") as f:
        return f.read(2) == b"#!"


def is_elf(path: Path) -> bool:
    with path.open("rb") as f:
        return f.read(4) == b"ELF"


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
            # Windows has no Unix modes: it would make folders (even /usr) 0777 and no file executable.
            script = path.is_file() and is_script(path)
            if path.is_dir() or script or is_elf(path) or path.parent.name in {"bin", "init.d"}:
                info.mode = 0o755
            if path.is_file():
                data = path.read_bytes().replace(b"\r\n", b"\n") if script else path.read_bytes()
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))
            else:
                tar.addfile(info)
    return buffer.getvalue()


def main() -> None:
    parser = argparse.ArgumentParser(description="Build an opkg .ipk package")
    parser.add_argument("package", type=Path, help="folder with control/ and optionally data/")
    parser.add_argument("-o", "--output", type=Path, required=True)
    args = parser.parse_args()
    control = args.package / "control"
    if not (control / "control").is_file():
        raise SystemExit(f"{control / 'control'} is missing")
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
