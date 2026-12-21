"""Writes a build's NOTICES.md: the licence of every piece of other projects' code it ships. Refuses a licence
that isn't in about.toml's accepted list, and a licence file in a crate's folder that VENDORED doesn't name.

    python notices/notices.py check
    python notices/notices.py write desktop --out target/notices/desktop/NOTICES.md
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from dataclasses import dataclass
from fnmatch import fnmatchcase
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
ABOUT_CONFIG = Path(__file__).resolve().parent / "about.toml"

WINDOWS = "x86_64-pc-windows-msvc"
KEYBOARD = "aarch64-unknown-linux-gnu"
SCANNER = "thumbv6m-none-eabi"
WEBASSEMBLY = "wasm32-unknown-unknown"


@dataclass(frozen=True)
class RustProgram:
    manifest: str
    target: str


@dataclass(frozen=True)
class Native:
    name: str
    package: str
    files: tuple[str, ...]


@dataclass(frozen=True)
class Artifact:
    title: str
    rust: tuple[RustProgram, ...]
    frontends: tuple[str, ...] = ()
    natives: tuple[Native, ...] = ()


@dataclass(frozen=True)
class Notice:
    heading: str
    text: str
    used_by: tuple[str, ...]


@dataclass(frozen=True)
class Section:
    heading: str
    notices: tuple[Notice, ...]


NATIVES = (
    Native("Slang", "slang", ("slang.dll", "slang-*.dll", "gfx.dll", "slangc.exe", "slangd.exe")),
    Native("Luau", "luau", ("glassdeck_luau_check.dll", "luau-lsp.exe")),
    Native("luau-lsp", "luau-lsp", ("luau-lsp.exe",)),
    Native("astcenc", "astcenc", ("glassdeck_astc_*.dll",)),
    Native("Mesa", "glassdeck-shaderc", ("glassdeck-shaderc.exe",)),
    Native("llvm-mingw", "llvm-mingw", ("glassdeck-shaderc.exe",)),
)
NATIVES_WITH_NOTHING_BUILT_IN = ("glassdeck_slang.dll",)

ARTIFACTS = {
    "desktop": Artifact(
        "Glassdeck for Windows",
        rust=(
            RustProgram("apps/desktop/src-tauri/Cargo.toml", WINDOWS),
            RustProgram("crates/glassdeckd/Cargo.toml", WINDOWS),
            RustProgram("crates/glassdeck/Cargo.toml", WINDOWS),
            RustProgram("crates/glassdeck-preview/Cargo.toml", WEBASSEMBLY),
        ),
        frontends=("apps/desktop",),
        natives=NATIVES,
    ),
    "keyboard": Artifact(
        "Glassdeck for the keyboard",
        rust=(
            RustProgram("crates/glassdeck-receiver/Cargo.toml", KEYBOARD),
            RustProgram("crates/glassdeck-gpu/Cargo.toml", KEYBOARD),
        ),
    ),
    "scanner": Artifact("Glassdeck's key scanner firmware", rust=(RustProgram("firmware/Cargo.toml", SCANNER),)),
}

VENDORED = {
    "apps/desktop/src-tauri/windows/LICENSE.nsis": "NSIS",
    "apps/desktop/src-tauri/windows/LICENSE.nsis-tauri-utils": "nsis-tauri-utils",
    "crates/glassdeck-astc/LICENSE.astcenc": "astcenc",
    "crates/glassdeck-layout/LICENSE.keyglass": "Keyglass",
    "crates/glassdeck-scanner-dsp/LICENSE.keyglass": "Keyglass",
    "crates/glassdeck-scanner-proto/LICENSE.keyglass": "Keyglass",
    "crates/glassdeck-scanner-usb/LICENSE.keyglass": "Keyglass",
    "crates/glassdeck-slang/slang/LICENSE.pcg3d": "PCG3D",
    "crates/glassdeck-widget/fonts/OFL.txt": "Noto Sans JP",
    "crates/murrine/LICENSE.libgpucounters": "libGPUCounters",
    "crates/murrine/LICENSE.mesa": "Mesa",
    "crates/murrine/genxml/mesa-26.3.1/LICENSE": "Mesa",
    "firmware/LICENSE.keyglass": "Keyglass",
    "firmware/littlefs/LICENSE.md": "littlefs",
    "firmware/vendor/rp2040-hal/LICENSE-APACHE": "rp2040-hal",
    "firmware/vendor/rp2040-hal/LICENSE-MIT": "rp2040-hal",
    "firmware/vendor/rp2040-hal/NOTICE": "rp2040-hal",
}
LICENCE_FILE = re.compile(r"^(LICEN[CS]E|COPYING|NOTICE|OFL)([.-].*)?$")
NOT_SOURCE = {"target", "node_modules", ".git"}


class Refused(Exception):
    pass


def satisfied(expression: str, accepted: frozenset[str]) -> bool:
    tokens = re.findall(r"[()]|[^\s()]+", expression)
    value, rest = _any_of(tokens, accepted, expression)
    if rest:
        raise Refused(f"can't read the licence expression '{expression}'")
    return value


def _any_of(tokens: list[str], accepted: frozenset[str], expression: str) -> tuple[bool, list[str]]:
    value, tokens = _all_of(tokens, accepted, expression)
    while tokens[:1] == ["OR"]:
        right, tokens = _all_of(tokens[1:], accepted, expression)
        value = value or right
    return value, tokens


def _all_of(tokens: list[str], accepted: frozenset[str], expression: str) -> tuple[bool, list[str]]:
    value, tokens = _one(tokens, accepted, expression)
    while tokens[:1] == ["AND"]:
        right, tokens = _one(tokens[1:], accepted, expression)
        value = value and right
    return value, tokens


def _one(tokens: list[str], accepted: frozenset[str], expression: str) -> tuple[bool, list[str]]:
    if not tokens or tokens[0] in ("OR", "AND", "WITH", ")"):
        raise Refused(f"can't read the licence expression '{expression}'")
    if tokens[0] == "(":
        value, tokens = _any_of(tokens[1:], accepted, expression)
        if tokens[:1] != [")"]:
            raise Refused(f"can't read the licence expression '{expression}'")
        return value, tokens[1:]
    if tokens[1:2] == ["WITH"]:
        return " ".join(tokens[:3]) in accepted, tokens[3:]
    return tokens[0] in accepted, tokens[1:]


def crate_notices(about: dict) -> list[Notice]:
    notices = []
    for licence in about["licenses"]:
        used_by = tuple(f"{use['crate']['name']} {use['crate']['version']}" for use in licence["used_by"] if use["crate"]["source"])
        if used_by:
            notices.append(Notice(licence["id"], licence["text"], used_by))
    return notices


def path_crates(about: dict) -> dict[str, Path]:
    return {
        crate["package"]["name"]: Path(crate["package"]["manifest_path"]).parent
        for crate in about["crates"]
        if crate["package"]["source"] is None
    }


def package_notices(packages: list[tuple[str, str, str]], accepted: frozenset[str]) -> list[Notice]:
    refused = [f"{name}: {expression}" for name, expression, _ in packages if not satisfied(expression, accepted)]
    if refused:
        raise Refused("JavaScript packages under a licence about.toml doesn't accept:\n  " + "\n  ".join(refused))
    return [Notice(expression, text, (name,)) for name, expression, text in packages]


def vendored_notices(found: list[tuple[str, str, str]]) -> list[Notice]:
    unknown = sorted(path for _, path, _ in found if path not in VENDORED)
    if unknown:
        raise Refused("licence files that VENDORED in notices/notices.py doesn't name:\n  " + "\n  ".join(unknown))
    return [Notice(VENDORED[path], text, (crate,)) for crate, path, text in found]


def native_notices(natives: tuple[Native, ...], shipped: list[str], licences: dict[str, list[tuple[str, str]]]) -> list[Notice]:
    def covers(native: Native, file: str) -> bool:
        return any(fnmatchcase(file, pattern) for pattern in native.files)

    uncovered = [file for file in shipped if file not in NATIVES_WITH_NOTHING_BUILT_IN and not any(covers(native, file) for native in natives)]
    if uncovered:
        raise Refused("native files that NATIVES in notices/notices.py doesn't name:\n  " + "\n  ".join(uncovered))
    notices = []
    for native in natives:
        files = tuple(file for file in shipped if covers(native, file))
        if not files:
            raise Refused(f"no native file matches {native.name}'s {', '.join(native.files)}")
        if not licences.get(native.package):
            raise Refused(f"no licence files for {native.package}: build the natives with native/build.py")
        notices += [Notice(f"{native.name}: {path}", text, files) for path, text in licences[native.package]]
    return notices


def merged(notices: list[Notice]) -> tuple[Notice, ...]:
    users: dict[tuple[str, str], set[str]] = {}
    for notice in notices:
        users.setdefault((notice.heading, notice.text.strip()), set()).update(notice.used_by)
    ordered = sorted(users.items(), key=lambda item: (item[0][0].lower(), item[0][1]))
    return tuple(Notice(heading, text, tuple(sorted(used_by))) for (heading, text), used_by in ordered)


def render(title: str, sections: list[Section]) -> str:
    lines = ["# Third-party notices", "", f"{title} includes code from the projects below, under the licences given here.", ""]
    for section in sections:
        if section.notices:
            lines += [f"## {section.heading}", ""]
        for notice in section.notices:
            fence = "`" * max([3, *(len(run) + 1 for run in re.findall(r"`+", notice.text))])
            lines += [f"### {notice.heading}", "", f"Used by {', '.join(notice.used_by)}.", "", f"{fence}text", notice.text, fence, ""]
    return "\n".join(lines)


def accepted_licences() -> frozenset[str]:
    return frozenset(tomllib.loads(ABOUT_CONFIG.read_text("utf-8"))["accepted"])


def run(command: list[str], folder: Path = REPO) -> str:
    result = subprocess.run(command, cwd=folder, capture_output=True, encoding="utf-8")
    if result.returncode != 0:
        raise Refused(f"{' '.join(command)} failed:\n{result.stderr.strip()}")
    return result.stdout


def cargo_about(program: RustProgram) -> dict:
    # Started from PowerShell, cargo-about refuses to write to a pipe.
    with tempfile.TemporaryDirectory() as folder:
        output = Path(folder) / "about.json"
        run([
            "cargo", "about", "generate", "--format", "json", "--locked", "--fail",
            "-c", str(ABOUT_CONFIG), "-m", str(REPO / program.manifest), "--target", program.target,
            "-o", str(output),
        ])
        return json.loads(output.read_text("utf-8"))


def licence_files(crate_dir: Path) -> list[Path]:
    found = []
    for folder, subfolders, files in os.walk(crate_dir):
        here = Path(folder)
        subfolders[:] = [name for name in subfolders if name not in NOT_SOURCE and not (here / name / "Cargo.toml").exists()]
        found += [here / name for name in files if LICENCE_FILE.match(name)]
    return found


def read(path: Path) -> str:
    return path.read_text("utf-8", errors="replace").strip()


def rust_sections(artifact: Artifact) -> tuple[list[Notice], list[Notice]]:
    crates, vendored = [], []
    for program in artifact.rust:
        about = cargo_about(program)
        crates += crate_notices(about)
        found = [
            (name, file.relative_to(REPO).as_posix(), read(file))
            for name, folder in path_crates(about).items()
            for file in licence_files(folder)
        ]
        vendored += vendored_notices(found)
    return crates, vendored


def frontend_packages(frontend: str) -> list[tuple[str, str, str]]:
    folder = REPO / frontend
    pnpm = shutil.which("pnpm")
    if pnpm is None or not (folder / "node_modules").is_dir():
        raise Refused(f"{frontend} needs pnpm and its packages: run pnpm install --frozen-lockfile there")
    packages = []
    for expression, entries in json.loads(run([pnpm, "licenses", "list", "--prod", "--json"], folder)).items():
        for entry in entries:
            for version, path in zip(entry["versions"], entry["paths"], strict=True):
                files = sorted(file for file in Path(path).iterdir() if file.is_file() and LICENCE_FILE.match(file.name.upper()))
                text = "\n\n".join(read(file) for file in files) or f"The package has no licence file. Its package.json gives {expression}."
                packages.append((f"{entry['name']} {version}", expression, text))
    return packages


def native_licences(folder: Path) -> dict[str, list[tuple[str, str]]]:
    licences = folder / "licenses"
    if not licences.is_dir():
        return {}
    return {
        package.name: [(file.relative_to(package).as_posix(), read(file)) for file in sorted(package.rglob("*")) if file.is_file()]
        for package in sorted(licences.iterdir())
        if package.is_dir()
    }


def notices_of(artifact: Artifact, accepted: frozenset[str], natives_dir: Path | None) -> list[Section]:
    crates, vendored = rust_sections(artifact)
    packages = [package for frontend in artifact.frontends for package in frontend_packages(frontend)]
    sections = [
        Section("Rust crates", merged(crates)),
        Section("JavaScript packages", merged(package_notices(packages, accepted))),
    ]
    if natives_dir is not None and artifact.natives:
        shipped = sorted(file.name for file in natives_dir.iterdir() if file.is_file())
        sections.append(Section("Native libraries and programs", merged(native_notices(artifact.natives, shipped, native_licences(natives_dir)))))
    sections.append(Section("Code from other projects in Glassdeck's source", merged(vendored)))
    return sections


def main() -> None:
    parser = argparse.ArgumentParser(description="Third-party notices for Glassdeck's builds")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("check", help="check every build's Rust and JavaScript licences against about.toml")
    write = commands.add_parser("write", help="write one build's NOTICES.md")
    write.add_argument("artifact", choices=ARTIFACTS)
    write.add_argument("--out", type=Path, required=True)
    write.add_argument("--natives", type=Path, default=REPO / "target" / "native", help="the built natives, for the desktop build")
    arguments = parser.parse_args()
    accepted = accepted_licences()
    try:
        if arguments.command == "check":
            for name, artifact in ARTIFACTS.items():
                counts = [f"{len({user for notice in section.notices for user in notice.used_by})} in {section.heading}" for section in notices_of(artifact, accepted, None)]
                print(f"{name}: accepted, {', '.join(counts)}")
            return
        artifact = ARTIFACTS[arguments.artifact]
        if artifact.natives and not arguments.natives.is_dir():
            raise Refused(f"{arguments.natives} doesn't exist: build the natives with native/build.py")
        arguments.out.parent.mkdir(parents=True, exist_ok=True)
        arguments.out.write_text(render(artifact.title, notices_of(artifact, accepted, arguments.natives)), "utf-8", newline="\n")
        print(f"wrote {arguments.out}")
    except Refused as refusal:
        sys.exit(f"notices: {refusal}")


if __name__ == "__main__":
    main()
