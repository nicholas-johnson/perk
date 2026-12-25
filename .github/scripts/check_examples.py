"""Require every standalone and paired run from this workflow's artifacts."""
import json
import sys
from pathlib import Path

APPS = ("hello", "todos", "account-demo", "lending-library", "checklist")
PLATFORMS = ("web", "android", "ios")


def required(platform):
    yield from ("Rust examples", "Test helpers", "Build")
    yield "Gallery" if platform == "web" else f"{platform} tools"
    for app in APPS:
        name = f"{app} / {platform}"
        yield name
        if platform != "web":
            yield f"{name} install"
            if app in ("lending-library", "checklist"):
                yield f"{name} + web / run 1"
                yield f"{name} + web / run 2"


def verify(directory):
    for platform in PLATFORMS:
        files = list((directory / f"examples-{platform}").rglob("report.json"))
        if len(files) != 1:
            raise ValueError(f"{platform}: expected one report, got {len(files)}")
        rows = json.loads(files[0].read_text())
        passed = set()
        for row in rows:
            name = row["name"]
            if row["status"] != "passed" or name in passed:
                raise ValueError(f"{platform}: failed, blocked or repeated check {row}")
            passed.add(name)
        missing = set(required(platform)) - passed
        if missing:
            raise ValueError(f"{platform}: missing checks {sorted(missing)}")
        print(f"{platform}: {len(passed)} checks passed")


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
