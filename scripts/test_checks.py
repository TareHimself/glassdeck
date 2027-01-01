import json
import os
import re
import shutil
import stat
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path
from unittest import mock

REPO = Path(__file__).resolve().parent.parent
CHECKS = ["build", "types", "lint", "unused", "test"]
AREAS = {"build": ["app"], "types": ["rust", "app"], "lint": ["rust", "app", "keyboard"], "unused": ["rust", "app"], "test": ["rust", "app", "tools"]}


def bash():
    """Git's bash on Windows, where plain `bash` can be WSL's."""
    if os.name != "nt":
        return "bash"
    git = Path(subprocess.check_output(["git", "--exec-path"], text=True).strip())
    return str(next(folder / "bin/bash.exe" for folder in git.parents if (folder / "bin/bash.exe").is_file()))


def link_folder(link, target):
    if os.name == "nt":
        subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(target)], check=True, stdout=subprocess.DEVNULL)
    else:
        link.symlink_to(target)


def delete_read_only(delete, path, _error):
    """Git's objects are read-only, which stops Windows from deleting them."""
    os.chmod(path, stat.S_IWRITE)
    delete(path)


def lines_named(output, place):
    """The lines of the planted file that `place` finds in a check's output."""
    return sorted({int(line) for line in re.findall(place, output)})


class PlantedMistakes(unittest.TestCase):
    """Each mistake goes in a copy of the repo, so the real files are never touched."""

    @classmethod
    def setUpClass(cls):
        cls.scratch = Path(tempfile.mkdtemp(prefix="glassdeck-checks-"))
        cls.copy = cls.scratch / "repo"
        listed = subprocess.check_output(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=REPO).decode()
        for name in filter(None, listed.split("\0")):
            if (REPO / name).is_file():
                (cls.copy / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(REPO / name, cls.copy / name)
        # check:ui names the commit its boards are from.
        git = ["git", "-c", "user.name=checks", "-c", "user.email=checks@localhost", "-c", "commit.gpgsign=false"]
        subprocess.run([*git, "init", "--quiet"], cwd=cls.copy, check=True)
        subprocess.run([*git, "commit", "--quiet", "--allow-empty", "-m", "copy"], cwd=cls.copy, check=True)
        app = Path("apps/desktop")
        shutil.copytree(REPO / app / "src/generated", cls.copy / app / "src/generated", dirs_exist_ok=True)
        cls.packages = cls.copy / app / "node_modules"
        link_folder(cls.packages, REPO / app / "node_modules")

    @classmethod
    def tearDownClass(cls):
        # The link goes first, so deleting the copy can't reach the real packages.
        cls.packages.rmdir() if os.name == "nt" else cls.packages.unlink()
        shutil.rmtree(cls.scratch, onexc=delete_read_only)

    def plant(self, file, text, after=""):
        path = self.copy / file
        before = path.read_text(encoding="utf8") if path.exists() else None
        head, mark, tail = (before or "").rpartition(after) if after else (before or "", "", "")
        path.write_text(head + mark + text + tail, encoding="utf8")
        self.addCleanup(lambda: path.unlink() if before is None else path.write_text(before, encoding="utf8"))

    def run_script(self, *command):
        env = {**os.environ, "CARGO_TARGET_DIR": str(REPO / "target/check-tests")}
        ran = subprocess.run([bash(), *command], cwd=self.copy, env=env, capture_output=True, text=True, encoding="utf8", errors="replace")
        return ran.returncode, ran.stdout + ran.stderr

    def assert_refused(self, check, area, because):
        code, output = self.run_script("scripts/check.sh", check, area)
        self.assertNotEqual(code, 0, f"{check} {area} passed")
        self.assertIn(because, output)

    def assert_passes(self, check, area):
        code, output = self.run_script("scripts/check.sh", check, area)
        self.assertEqual(code, 0, output[-3000:])

    def test_a_rust_lint_warning_fails(self):
        self.plant("crates/glassdeck-paths/src/lib.rs", "\npub fn planted(n: u32) -> u32 {\n    return n;\n}\n")
        self.assert_refused("lint", "rust", "needless_return")

    def test_a_library_that_prints_fails(self):
        self.plant("crates/glassdeck-astc/src/lib.rs", '\npub fn planted() {\n    eprintln!("something failed");\n}\n')
        self.assert_refused("lint", "rust", "print_stderr")

    def test_a_lint_warning_in_the_keyboards_linux_code_fails(self):
        self.plant("crates/glassdeck-receiver/src/linux/mod.rs", "\npub fn planted(n: u32) -> u32 {\n    return n;\n}\n")
        self.assert_refused("lint", "keyboard", "needless_return")

    def test_linux_code_that_does_not_compile_fails(self):
        self.plant("crates/glassdeck-receiver/src/linux/mod.rs", '\npub fn planted() -> u32 {\n    "text"\n}\n')
        self.assert_refused("lint", "keyboard", "mismatched types")

    def test_the_keyboards_code_is_linted_without_docker(self):
        with mock.patch.dict(os.environ, {"DOCKER_HOST": "tcp://127.0.0.1:1"}):
            self.assert_passes("lint", "keyboard")
            self.plant("crates/glassdeck-receiver/src/linux/mod.rs", "\npub fn planted(n: u32) -> u32 {\n    return n;\n}\n")
            code, output = self.run_script("scripts/check.sh", "lint")
            self.assertNotEqual(code, 0)
            self.assertIn("needless_return", output)

    def test_a_rust_exception_needs_a_reason(self):
        self.assert_passes("lint", "rust")
        self.plant("crates/glassdeck-paths/src/lib.rs", "\n#[allow(clippy::needless_return)]\npub fn planted(n: u32) -> u32 {\n    return n;\n}\n")
        self.assert_refused("lint", "rust", "allow_attributes_without_reason")

        # Clippy only sees the exceptions of the system it runs for.
        listed = subprocess.check_output(["git", "ls-files", "crates/*.rs", "apps/*.rs"], cwd=REPO, text=True).split()
        for name in filter(lambda name: (REPO / name).is_file(), listed):
            code = (REPO / name).read_text(encoding="utf8")
            for exception in re.finditer(r"#!?\[(?:[^\]\n]*, )?(?:allow|expect)\([^\]]*\]", code):
                self.assertIn("reason = ", exception[0], name)

    def test_a_frontend_lint_problem_fails(self):
        self.plant("apps/desktop/src/planted.ts", 'import { useState } from "react";\nexport function usePlanted(on: boolean) {\n  return on ? useState(0) : null;\n}\n')
        self.assert_refused("lint", "app", "react-hooks/rules-of-hooks")

    def test_a_text_without_a_value_it_needs_fails(self):
        lines = ['import { t } from "./texts";', 'export const right = t("overview.remove", { title: "Clock" });']
        wrong = ["", ", {}", ', { name: "Clock" }']
        lines += ['export const wrong%d = t("overview.remove"%s);' % (n, values) for n, values in enumerate(wrong)]
        self.plant("apps/desktop/src/planted.ts", "\n".join(lines) + "\n")
        _, output = self.run_script("scripts/check.sh", "types", "app")
        self.assertEqual(lines_named(output, r"src/planted\.ts\((\d+),"), [3, 4, 5], output[-3000:])

    def test_a_text_that_does_not_exist_fails(self):
        self.plant("apps/desktop/src/planted.ts", 'import { t } from "./texts";\nexport const planted = t("overview.planted");\n')
        self.assert_refused("types", "app", '"overview.planted"')

    def test_a_screen_with_a_text_of_its_own_fails(self):
        texts = {
            "between tags": "<p>Clock settings</p>",
            "in an attribute": '<button aria-label="Clock" />',
            "put together": "<p>{`Delete ${name}`}</p>",
            "in one of two": '<p>{name ? "Save" : "Saved"}</p>',
            "in an attribute, one of two": '<button aria-label={name ? "Pause" : "Play"} />',
            "only sometimes": '<p>{name && "saved"}</p>',
            "as a fallback": '<button title={name || "clock"} />',
            "after a number": "<p>{`${name} files`}</p>",
            "joined": '<p>{name + " files"}</p>',
            "in a list": '<Rows rows={[{ name: "Always" }]} />',
            "in a list, one of two": '<Rows rows={[{ name: name ? "Hide" : "Show" }]} />',
        }
        screens = ["export const Planted%d = ({ name }: { name: string }) => %s;" % (n, shown) for n, shown in enumerate(texts.values(), start=1)]
        self.plant("apps/desktop/src/screens/Planted.tsx", "\n".join(screens) + "\n")
        _, output = self.run_script("scripts/check.sh", "lint", "app")
        refused = lines_named(output, r"(?m)^ +(\d+):\d+ .* to src/texts/en\.ts, and show it with t\(\)")
        self.assertEqual([where for n, where in enumerate(texts, start=1) if n not in refused], [], output[-3000:])

    def test_unused_code_fails(self):
        self.plant("apps/desktop/src/planted.ts", "export const planted = 1;\n")
        self.assert_refused("unused", "app", "planted.ts")
        self.plant("crates/glassdeck-astc/Cargo.toml", "fontdue.workspace = true\n", after="[dependencies]\n")
        self.assert_refused("unused", "rust", "fontdue")

    def test_only_a_new_long_function_fails(self):
        self.assert_passes("lint", "app")
        self.plant("apps/desktop/src/planted.ts", "export function planted(n: number) {\n" + "  n += 1;\n" * 100 + "  return n;\n}\n")
        self.assert_refused("lint", "app", "max-lines-per-function")
        self.plant("crates/glassdeck-paths/src/lib.rs", "\npub fn planted(mut n: u32) -> u32 {\n" + "    n += 1;\n" * 101 + "    n\n}\n")
        self.assert_refused("lint", "rust", "too_many_lines")

    def test_a_forbidden_import_fails(self):
        self.plant("apps/desktop/src/components/planted.ts", 'export { Settings } from "../screens/Settings";\n')
        self.assert_refused("lint", "app", "doesn't let apps/desktop/src/components import from apps/desktop/src/screens")

    def test_a_story_without_a_matching_test_fails(self):
        refusals = [
            ("crates/glassdeck-paths/src/lib.rs", "no_such_test"),
            ("apps/desktop/e2e/askLater.spec.ts", "no_such_test"),
            ("notices/test_notices.py", "no_such_test"),
            ("notices/test_notices.py", "test_one_licenc"),
            ("apps/desktop/e2e/askLater.spec.ts", "before the call or before the answer"),
        ]
        for file, name in refusals:
            with self.subTest(file=file, name=name):
                code, output = self.run_script("scripts/story.sh", file, name)
                self.assertNotEqual(code, 0, output)
                self.assertIn(f"no test called {name} passed in {file}", output)

        real_tests = [
            ("crates/glassdeck-paths/src/lib.rs", "a_file_written_atomically_is_replaced_whole_with_nothing_left_beside_it", {}),
            ("apps/desktop/e2e/language.spec.ts", "Ctrl+S saves from the editor", {}),
            # Playwright marks a pass differently in Windows Terminal.
            ("apps/desktop/e2e/language.spec.ts", "Ctrl+S saves from the editor", {"WT_SESSION": "1"}),
            ("notices/test_notices.py", "test_one_licence", {}),
        ]
        for file, name, terminal in real_tests:
            with self.subTest(file=file, name=name, terminal=terminal), mock.patch.dict(os.environ, terminal):
                code, output = self.run_script("scripts/story.sh", file, name)
                self.assertEqual(code, 0, output)


def workflow_text(name):
    return (REPO / f".github/workflows/{name}.yml").read_text(encoding="utf8")


def github_jobs(name="ci"):
    workflow = workflow_text(name)
    return {name: body for name, body in re.findall(r"(?ms)^  ([\w-]+):\n(.*?)(?=^  [\w-]+:\n|\Z)", workflow.split("\njobs:\n")[1])}


def needed_by_the_required_check(jobs, name="ci"):
    return re.search(r"needs: \[(.*)\]", jobs[name])[1].split(", ")


class GitHub(unittest.TestCase):
    def test_a_pull_request_runs_every_job_once_and_waits_for_all_of_them(self):
        for name in ["ci", "builds"]:
            with self.subTest(workflow=name):
                self.assertIn("\non:\n  push:\n    branches: [main]\n  pull_request:\n\n", workflow_text(name))
                jobs = github_jobs(name)
                # GitHub counts a skipped required check as passed.
                conditions = {job: found for job, body in jobs.items() if (found := re.findall(r"(?m)^    if: (.*)$", body))}
                self.assertEqual(conditions, {name: ["always()"]})
                self.assertEqual(set(needed_by_the_required_check(jobs, name)), set(jobs) - {name})

    def test_a_required_check_fails_unless_every_job_passed(self):
        for name in ["ci", "builds"]:
            jobs = github_jobs(name)
            needed = needed_by_the_required_check(jobs, name)
            script = textwrap.dedent(jobs[name].split("run: |\n")[1])
            for failing in needed:
                for result, passes in [("success", True), ("failure", False), ("cancelled", False), ("skipped", False)]:
                    with self.subTest(workflow=name, job=failing, result=result):
                        results = " ".join(result if job == failing else "success" for job in needed)
                        ran = subprocess.run([bash(), "-e", "-c", script], env={**os.environ, "RESULTS": results}, capture_output=True)
                        self.assertEqual(ran.returncode == 0, passes)

    def test_the_required_check_waits_for_the_keyboards_lint(self):
        jobs = github_jobs()
        [linting] = [name for name, body in jobs.items() if "run: bash scripts/check.sh lint keyboard\n" in body]
        self.assertNotIn("continue-on-error", jobs[linting])
        self.assertIn(linting, needed_by_the_required_check(jobs))

    def test_github_runs_the_same_commands_on_every_pull_request(self):
        commands = json.loads((REPO / ".charter/config.json").read_text(encoding="utf8"))["commands"]
        self.assertEqual([commands[check] for check in CHECKS], [f"bash scripts/check.sh {check}" for check in CHECKS])

        jobs = github_jobs()
        for check, areas in AREAS.items():
            for area in areas:
                command = f"run: bash scripts/check.sh {check} {area}"
                running = [name for name, body in jobs.items() if re.search(rf"(?m){re.escape(command)}$", body)]
                self.assertTrue(running, f"no job has `{command}`")
                self.assertIn(running[0], needed_by_the_required_check(jobs))


if __name__ == "__main__":
    unittest.main()
