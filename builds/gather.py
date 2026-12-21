"""Puts one build's files and its NOTICES.md in target/builds/<name>, the folder CI uploads, and prints <name>.
Build first, as builds.yml does.

    python builds/gather.py keyboard
    python builds/gather.py desktop --label main.abc1234
    python builds/gather.py packages target/builds/glassdeck-desktop-<version>+main.abc1234 target/builds/glassdeck-keyboard-<id>
    python builds/gather.py scanner --label main.abc1234
    python builds/gather.py installer target/builds/glassdeck-desktop-<version>+main.abc1234

`packages` is its own step so CI can build the desktop without waiting for the keyboard.
`installer` makes target/builds/<name>-setup.exe, which installs exactly the files in that folder.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
NATIVE = REPO / "target" / "native"
PACKAGES = REPO / "target" / "packages"
DESKTOP = REPO / "apps" / "desktop"
APP = "glassdeck-desktop.exe"


@dataclass(frozen=True)
class Build:
    name: str
    files: list[Path]


class Missing(Exception):
    pass


def version(manifest: Path) -> str:
    return tomllib.loads(manifest.read_text("utf-8"))["package"]["version"]


def desktop(label: str) -> Build:
    release = REPO / "target" / "release"
    programs = [release / f"{name}.exe" for name in ("glassdeck-desktop", "glassdeckd", "glassdeck")]
    if not NATIVE.is_dir():
        raise Missing(f"{NATIVE} doesn't exist: build the natives with native/build.py")
    natives = sorted(file for file in NATIVE.iterdir() if file.is_file())
    name = f"glassdeck-desktop-{version(REPO / 'apps/desktop/src-tauri/Cargo.toml')}+{label}"
    return Build(name, programs + natives)


def keyboard() -> Build:
    build = PACKAGES / "stage" / "glassdeck-bootstrap" / "data/usr/lib/glassdeck/build.json"
    if not build.is_file():
        raise Missing(f"{build} doesn't exist: build the packages with device/build-packages.sh")
    build_id = json.loads(build.read_text("utf-8"))["id"]
    return Build(f"glassdeck-keyboard-{build_id}", sorted(PACKAGES.glob("*.ipk")))


def scanner(label: str) -> Build:
    uf2 = REPO / "firmware/target/thumbv6m-none-eabi/release/glassdeck-scanner.uf2"
    return Build(f"glassdeck-scanner-{version(REPO / 'firmware/Cargo.toml')}+{label}", [uf2])


def gather(artifact: str, build: Build) -> None:
    missing = [str(file) for file in build.files if not file.is_file()]
    if missing:
        raise Missing("not built:\n  " + "\n  ".join(missing))
    out = REPO / "target" / "builds" / build.name
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    for file in build.files:
        shutil.copy2(file, out / file.name)
    notices = [sys.executable, str(REPO / "notices/notices.py"), "write", artifact, "--out", str(out / "NOTICES.md")]
    subprocess.run(notices, check=True, stdout=sys.stderr)


def carry_packages(desktop_build: Path, keyboard_build: Path) -> None:
    if not (desktop_build / APP).is_file():
        raise Missing(f"{desktop_build} has no {APP}: gather the desktop build first")
    ipks = sorted(keyboard_build.glob("*.ipk"))
    if not ipks:
        raise Missing(f"{keyboard_build} has no .ipk: gather the keyboard build first")
    notices = keyboard_build / "NOTICES.md"
    if not notices.is_file():
        raise Missing(f"{notices} doesn't exist: gather the keyboard build first")
    packages = desktop_build / "packages"
    shutil.rmtree(packages, ignore_errors=True)
    packages.mkdir()
    for file in ipks + [notices]:
        shutil.copy2(file, packages / file.name)


def installer(desktop_build: Path) -> Path:
    if not (desktop_build / APP).is_file():
        raise Missing(f"{desktop_build} has no {APP}: gather the desktop build first")
    if not (desktop_build / "packages").is_dir():
        raise Missing(f"{desktop_build} has no packages/: put the keyboard build in it first")
    # Tauri takes the app from the target folder and stamps it, so it gets its own copy.
    target = REPO / "target" / "installer"
    shutil.rmtree(target, ignore_errors=True)
    (target / "release").mkdir(parents=True)
    shutil.copy2(desktop_build / APP, target / "release" / APP)
    beside = {str(file.resolve()): file.relative_to(desktop_build).as_posix() for file in sorted(desktop_build.rglob("*")) if file.is_file() and file.name != APP}
    config = target / "tauri.json"
    config.write_text(json.dumps({"bundle": {"resources": beside}}), "utf-8")
    pnpm = shutil.which("pnpm")
    if pnpm is None:
        raise Missing("pnpm isn't installed")
    subprocess.run(
        [pnpm, "tauri", "bundle", "--bundles", "nsis", "--config", str(config)],
        cwd=DESKTOP,
        env={**os.environ, "CARGO_TARGET_DIR": str(target)},
        check=True,
        stdout=sys.stderr,
    )
    [made] = (target / "release" / "bundle" / "nsis").glob("*-setup.exe")
    out = REPO / "target" / "builds" / f"{desktop_build.resolve().name}-setup.exe"
    out.parent.mkdir(parents=True, exist_ok=True)
    return Path(shutil.move(made, out))


def main() -> None:
    parser = argparse.ArgumentParser(description="Gather one build's files for upload")
    commands = parser.add_subparsers(dest="command", required=True)
    for artifact in ("desktop", "keyboard", "scanner"):
        command = commands.add_parser(artifact, help=f"gather the {artifact} build")
        if artifact != "keyboard":
            command.add_argument("--label", required=True, help="where the build is from and its commit, like main.abc1234 or pr42.abc1234")
    carry = commands.add_parser("packages", help="put a gathered keyboard build in a gathered desktop build's packages/")
    carry.add_argument("desktop_build", type=Path)
    carry.add_argument("keyboard_build", type=Path)
    install = commands.add_parser("installer", help="make the Windows installer from a gathered desktop build that has its packages/")
    install.add_argument("desktop_build", type=Path)
    arguments = parser.parse_args()
    try:
        match arguments.command:
            case "packages":
                carry_packages(arguments.desktop_build, arguments.keyboard_build)
                return
            case "installer":
                print(installer(arguments.desktop_build).name)
                return
            case "desktop":
                build = desktop(arguments.label)
            case "keyboard":
                build = keyboard()
            case "scanner":
                build = scanner(arguments.label)
        gather(arguments.command, build)
    except Missing as missing:
        sys.exit(f"gather: {missing}")
    print(build.name)


if __name__ == "__main__":
    main()
