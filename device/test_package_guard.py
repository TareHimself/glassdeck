"""Tests the keyboard package guard: python device/test_package_guard.py"""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import package_guard

DEVICE = Path(__file__).parent

REFUSED = [
    "dd if=x.img of=/dev/mmcblk0p3",
    "dd if=x.img of=$dev",
    "cat x.img > /dev/mmcblk0p3",
    'cat x.img >"/dev/block/by-name/boot"',
    "mkfs.ext4 /dev/mmcblk0p8",
    "blkdiscard /dev/mmcblk0",
    "devmem 0xfde60000 32 1",
    "head -c 4 /dev/mem",
    "echo performance > /sys/class/devfreq/fde60000.gpu/governor",
    "echo 900000000 | tee /sys/class/devfreq/fde60000.gpu/max_freq",
    "echo 1 > /sys/kernel/debug/regulator/vdd_gpu/voltage",
    "cat /sys/kernel/debug/mali0/job_fault",
    "rm -rf /usr/lib/garfield",
    "cp new /usr/lib/garfield/garfield",
    "sed -i s/a/b/ /usr/lib/garfield/scripts/flux-weston-autolaunch.sh",
]
ALLOWED = [
    "# dd of=/dev/mmcblk0 would break the keyboard",
    "cat /sys/class/devfreq/*gpu*/governor 2>/dev/null",
    'dd if="/dev/$n" bs=1M count=4 2>/dev/null',
    'tar -czf "$OUT/files.tar.gz" /etc /usr/lib/garfield 2>>"$LOG"',
    "cmp /usr/bin/a.sh /usr/lib/garfield/scripts/a.sh",
    "echo 0 > /home/root/glassdeck/armed",
]


def package(root: Path, files: dict[str, bytes]) -> Path:
    files = {"control/control": b"Package: glassdeck-try\n", **files}
    for name, data in files.items():
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_bytes(data)
    return root


class PackageGuard(unittest.TestCase):
    def test_lines_that_could_break_the_keyboard_are_refused(self):
        for line in REFUSED:
            with self.subTest(line):
                self.assertTrue(package_guard.script_problems("postinst", line))

    def test_reading_and_our_own_files_are_allowed(self):
        for line in ALLOWED:
            with self.subTest(line):
                self.assertEqual(package_guard.script_problems("postinst", line), [])

    def test_every_package_in_the_repo_passes(self):
        packages = [p for p in (DEVICE / "packages").iterdir() if (p / "control").is_dir()]
        self.assertTrue(packages)
        for folder in packages:
            with self.subTest(folder.name):
                self.assertEqual(package_guard.problems(folder), [])

    def test_files_only_go_in_our_folders(self):
        for name, allowed in [("usr/lib/glassdeck/x", True), ("usr/lib/garfield/garfield", False), ("usr/bin/x", False), ("usr/lib/libmali.so", False), ("etc/init.d/S01x", False)]:
            with self.subTest(name), tempfile.TemporaryDirectory() as root:
                self.assertEqual(package_guard.problems(package(Path(root), {f"data/{name}": b"x"})) == [], allowed)

    def test_a_program_that_names_a_partition_is_refused(self):
        with tempfile.TemporaryDirectory() as root:
            self.assertTrue(package_guard.problems(package(Path(root), {"data/usr/lib/glassdeck/x": b"\x7fELF..../dev/mmcblk0"})))

    def test_build_ipk_writes_nothing_for_a_refused_package(self):
        with tempfile.TemporaryDirectory() as root:
            folder = package(Path(root) / "bad", {"control/postinst": b"#!/bin/sh\nrm -rf /usr/lib/garfield\n"})
            out = Path(root) / "bad.ipk"
            run = subprocess.run([sys.executable, DEVICE / "build-ipk.py", folder, "-o", out], capture_output=True, text=True)
            self.assertNotEqual(run.returncode, 0)
            self.assertIn("garfield", run.stderr)
            self.assertFalse(out.exists())


if __name__ == "__main__":
    unittest.main()
