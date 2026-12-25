"""Regression tests for the evidence and version used to cut a release."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from check_examples import PLATFORMS, required, verify

SCRIPTS = Path(__file__).resolve().parent


class ExampleGate(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for platform in PLATFORMS:
            report = self.report(platform)
            report.parent.mkdir(parents=True)
            report.write_text(json.dumps([
                {"name": name, "status": "passed"} for name in required(platform)
            ]))

    def report(self, platform):
        return self.root / f"examples-{platform}" / "run" / "report.json"

    def test_complete(self):
        verify(self.root)

    def test_no_partial_runs(self):
        for platform in ("android", "ios"):
            report = self.report(platform)
            rows = json.loads(report.read_text())
            for app in ("lending-library", "checklist"):
                for attempt in (1, 2):
                    name = f"{app} / {platform} + web / run {attempt}"
                    report.write_text(json.dumps([row for row in rows if row["name"] != name]))
                    with self.assertRaisesRegex(ValueError, "missing checks"):
                        verify(self.root)
            report.write_text(json.dumps(rows))

    def test_blocked_or_failed(self):
        report = self.report("android")
        rows = json.loads(report.read_text())
        for status in ("blocked", "failed", "skipped"):
            rows[-1]["status"] = status
            report.write_text(json.dumps(rows))
            with self.assertRaisesRegex(ValueError, status):
                verify(self.root)

    def test_missing_or_ambiguous_report(self):
        report = self.report("web")
        other = report.parent.parent / "report.json"
        shutil.copy(report, other)
        with self.assertRaisesRegex(ValueError, "got 2"):
            verify(self.root)
        report.unlink()
        other.unlink()
        with self.assertRaisesRegex(ValueError, "got 0"):
            verify(self.root)


class VersionSelection(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.git("init", "-q")
        self.git("config", "user.name", "CI")
        self.git("config", "user.email", "ci@example.org")
        scripts = self.repo / ".github/scripts"
        scripts.mkdir(parents=True)
        shutil.copy(SCRIPTS / "sync-versions.py", scripts)
        for directory in ("crates/perk-test/runner", "editors/vscode"):
            path = self.repo / directory
            path.mkdir(parents=True)
            (path / "package.json").write_text('{"version":"0.19.2"}')
            (path / "package-lock.json").write_text('{"version":"0.19.2","packages":{"":{}}}')
        self.manifest = self.repo / "Cargo.toml"
        self.manifest.write_text(
            '[workspace]\n[workspace.package]\nversion = "0.19.2"\n'
            '[package]\nname = "fixture"\nversion.workspace = true\nedition = "2021"\n'
            '[lib]\npath = "crates/lib.rs"\n'
        )
        (self.repo / "crates/lib.rs").touch()
        self.commit()
        self.git("tag", "v0.19.2")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, text=True).strip()

    def commit(self):
        self.git("add", ".")
        self.git("commit", "-qm", "Test change")

    def prepare(self):
        output = self.root / "output"
        output.write_text("")
        subprocess.run(["bash", SCRIPTS / "prepare-release.sh"], check=True, cwd=self.repo,
                       env={**os.environ, "GITHUB_EVENT_NAME": "push", "GITHUB_OUTPUT": str(output),
                            "RUNNER_TEMP": str(self.root), "CARGO_NET_OFFLINE": "true"})
        self.assertEqual(self.git("tag"), "v0.19.2")
        return dict(line.split("=") for line in output.read_text().splitlines())

    def test_existing_tag_and_docs_push_do_not_cut_a_release(self):
        self.assertEqual(self.prepare(), {})
        (self.repo / "README.md").write_text("Docs")
        self.commit()
        self.assertEqual(self.prepare(), {})

    def test_manual_version_is_checked_unchanged(self):
        self.manifest.write_text(self.manifest.read_text().replace("0.19.2", "0.20.0"))
        self.commit()
        self.assertEqual(self.prepare(), {"version": "0.20.0"})
        self.assertEqual(self.git("status", "--porcelain"), "")

    def test_automatic_version_produces_one_patch_for_all_jobs(self):
        (self.repo / "crates/lib.rs").write_text("pub fn hello() {}")
        self.commit()
        self.assertEqual(self.prepare(), {"version": "0.19.3", "patch": "true"})
        patch = (self.root / "version.patch").read_text()
        self.assertIn('+version = "0.19.3"', patch)
        self.assertIn('crates/perk-test/runner/package.json', patch)


if __name__ == "__main__":
    unittest.main()
