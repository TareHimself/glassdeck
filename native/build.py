"""Builds every native module with silo and copies each one's bin folder into target/native, the one
folder glassdeck looks in (GLASSDECK_NATIVE, else beside glassdeck.exe), and the licence files of every
package it built from into target/native/licenses/<package>.

    uv run python build.py
"""

import json
import shutil
import subprocess
import sys
from pathlib import Path

NATIVE_DIR = Path(__file__).resolve().parent
OUT_DIR = NATIVE_DIR.parent / "target" / "native"
LICENSES_DIR = OUT_DIR / "licenses"


def modules() -> list[Path]:
    return sorted(recipe.parent for recipe in NATIVE_DIR.glob("*/silopkg.py"))


def build(module: Path) -> dict:
    report_dir = NATIVE_DIR / "build-report" / module.name
    result = subprocess.run(["silo", "build", str(module), "--report", str(report_dir)], cwd=NATIVE_DIR, check=False)
    if result.returncode != 0:
        sys.exit(f"{module.name} failed to build: silo exited with {result.returncode}. See its output above, and {report_dir}")
    report = json.loads((report_dir / "report.json").read_text())
    if not report["ok"]:
        sys.exit(f"{module.name} failed to build; see {report_dir}")
    return report


def copy_licenses(report: dict) -> None:
    for package in report["packages"]:
        store = Path(package["store_path"])
        manifest = json.loads((store / "silo" / "package.json").read_text())
        for file in manifest["license_files"]:
            target = LICENSES_DIR / package["name"] / Path(file).relative_to("licenses")
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(store / file, target)


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    for module in modules():
        report = build(module)
        for library in (Path(report["store_path"]) / "bin").iterdir():
            shutil.copy2(library, OUT_DIR / library.name)
        copy_licenses(report)
        print(f"{module.name}: copied into {OUT_DIR}")


if __name__ == "__main__":
    main()
