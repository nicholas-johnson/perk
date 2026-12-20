"""Run from the repo root after changing workspace.package.version."""
import json
import re
from pathlib import Path

version = re.search(r'(?m)^version = "([^"]+)"$', Path("Cargo.toml").read_text())[1]

for manifest in Path("crates").glob("*/Cargo.toml"):
    original = manifest.read_text()
    updated = re.sub(
        r'^(perk[\w-]* = \{[^}\n]*\bversion = ")[^"]+"',
        rf'\g<1>{version}"',
        original,
        flags=re.MULTILINE,
    )
    if updated != original:
        manifest.write_text(updated)

for directory in (Path("crates/perk-test/runner"), Path("editors/vscode")):
    for filename in ("package.json", "package-lock.json"):
        path = directory / filename
        package = json.loads(path.read_text())
        package["version"] = version
        if filename == "package-lock.json":
            package["packages"][""]["version"] = version
        path.write_text(json.dumps(package, indent=2, ensure_ascii=False) + "\n")
