"""Puts one build's files and its NOTICES.md in target/builds/<name>, the folder CI uploads, and prints <name>.
Build first, as builds.yml does.

    python builds/gather.py keyboard
    python builds/gather.py desktop --label main.abc1234 --packages target/builds/glassdeck-keyboard-<id>
    python builds/gather.py scanner --label main.abc1234
"""

import argparse
import json
import shutil
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
NATIVE = REPO / "target" / "native"
PACKAGES = REPO / "target" / "packages"


@dataclass(frozen=True)
class Build:
    name: str
    files: list[Path]
    packages: list[Path]


class Missing(Exception):
    pass


def version(manifest: Path) -> str:
    return tomllib.loads(manifest.read_text("utf-8"))["package"]["version"]


def desktop(label: str, keyboard_build: Path) -> Build:
    release = REPO / "target" / "release"
    programs = [release / f"{name}.exe" for name in ("glassdeck-desktop", "glassdeckd", "glassdeck")]
    if not NATIVE.is_dir():
        raise Missing(f"{NATIVE} doesn't exist: build the natives with native/build.py")
    natives = sorted(file for file in NATIVE.iterdir() if file.is_file())
    ipks = sorted(keyboard_build.glob("*.ipk"))
    if not ipks:
        raise Missing(f"{keyboard_build} has no .ipk: gather the keyboard build first")
    packages = ipks + [keyboard_build / "NOTICES.md"]
    name = f"glassdeck-desktop-{version(REPO / 'apps/desktop/src-tauri/Cargo.toml')}+{label}"
    return Build(name, programs + natives, packages)


def keyboard() -> Build:
    build = PACKAGES / "stage" / "glassdeck-bootstrap" / "data/usr/lib/glassdeck/build.json"
    if not build.is_file():
        raise Missing(f"{build} doesn't exist: build the packages with device/build-packages.sh")
    build_id = json.loads(build.read_text("utf-8"))["id"]
    return Build(f"glassdeck-keyboard-{build_id}", sorted(PACKAGES.glob("*.ipk")), [])


def scanner(label: str) -> Build:
    uf2 = REPO / "firmware/target/thumbv6m-none-eabi/release/glassdeck-scanner.uf2"
    return Build(f"glassdeck-scanner-{version(REPO / 'firmware/Cargo.toml')}+{label}", [uf2], [])


def gather(artifact: str, build: Build) -> None:
    missing = [str(file) for file in build.files + build.packages if not file.is_file()]
    if missing:
        raise Missing("not built:\n  " + "\n  ".join(missing))
    out = REPO / "target" / "builds" / build.name
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    for file in build.files:
        shutil.copy2(file, out / file.name)
    if build.packages:
        (out / "packages").mkdir()
    for file in build.packages:
        shutil.copy2(file, out / "packages" / file.name)
    notices = [sys.executable, str(REPO / "notices/notices.py"), "write", artifact, "--out", str(out / "NOTICES.md")]
    subprocess.run(notices, check=True, stdout=sys.stderr)


def main() -> None:
    parser = argparse.ArgumentParser(description="Gather one build's files for upload")
    parser.add_argument("artifact", choices=("desktop", "keyboard", "scanner"))
    parser.add_argument("--label", help="where the build is from and its commit, like main.abc1234 or pr42.abc1234")
    parser.add_argument("--packages", type=Path, help="the gathered keyboard build, which the desktop build carries in packages/")
    arguments = parser.parse_args()
    if arguments.artifact != "keyboard" and not arguments.label:
        parser.error(f"{arguments.artifact} needs --label")
    if arguments.artifact == "desktop" and not arguments.packages:
        parser.error("desktop needs --packages")
    try:
        match arguments.artifact:
            case "desktop":
                build = desktop(arguments.label, arguments.packages)
            case "keyboard":
                build = keyboard()
            case "scanner":
                build = scanner(arguments.label)
        gather(arguments.artifact, build)
    except Missing as missing:
        sys.exit(f"gather: {missing}")
    print(build.name)


if __name__ == "__main__":
    main()
