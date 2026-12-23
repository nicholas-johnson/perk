"""Exercise the real bundler, CSS scanner and static exporter in a disposable app."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def check(app, tools):
    shutil.copytree(ROOT / "examples/hello", app)
    shutil.copy(ROOT / "Cargo.lock", app)
    cargo = app / "Cargo.toml"
    cargo.write_text(cargo.read_text().replace("../../crates", str(ROOT / "crates"))
                     .replace("edition.workspace = true", 'edition = "2024"')
                     .replace("version.workspace = true", 'version = "0.1.0"')
                     .replace("license.workspace = true", 'license = "MIT"'))
    public = app / "public"
    public.mkdir()
    entry = public / "widget.js"
    entry.write_text('export function mount() {}')
    page = app / "src/routes/index.perk"
    page.write_text(page.read_text().replace('<script lang="ts">',
                    '<script lang="ts">\n  useModule("./widget.js");'))
    config = app / "perk.toml"
    config.write_text('[build]\nbase = "/preview"\n')
    subprocess.run(["cargo", "update", "--workspace"], cwd=app, check=True)
    dist = app / "dist"
    assets = dist / "_perk"
    manifest = assets / "asset-manifest.json"

    trace = app.parent / "invocations"
    for tool in ["esbuild", "tailwindcss"]:
        wrapper = app / tool
        wrapper.write_text(f'#!/bin/sh\necho "{tool} $*" >> ../invocations\nexec "./node_modules/.bin/{tool}" "$@"\n')
        wrapper.chmod(0o755)

    def build(dev=False):
        trace.write_text("")
        subprocess.run(["cargo", "run", "--locked", "--", "build", "dist"], cwd=app,
                       env=dict(os.environ, PERK_DEV=str(int(dev)), PERK_TAILWIND=str(app / "tailwindcss")), check=True)
        return trace.read_text().splitlines()

    build()
    assert not manifest.exists() and (dist / "widget.js").read_bytes() == entry.read_bytes()
    (app / "node_modules").symlink_to(tools, target_is_directory=True)
    config.write_text(config.read_text() + '''
tailwind = true
asset_inputs = ["plugin.txt"]
module_command = ["./esbuild", "{entry}", "--bundle", "--format=esm", "--minify"]
''')
    plugin = app / "plugin.txt"
    plugin.write_text("v1")
    (app / "src/label.ts").write_text('export const label: string = "underline";')
    page.write_text(page.read_text().replace('  useModule(', """
  import { label } from "./src/label.ts";
  onMount(() => document.body.classList.add(label));
  useModule("""))
    def check_batch():
        js, css = build(True)
        assert js.startswith("esbuild ") and "public/widget.js" in js and "src/label.ts" in js, js
        assert css.startswith("tailwindcss "), css

    check_batch()
    initial = json.loads(manifest.read_text())
    # Force Cargo to rerun the build script without changing any tool inputs.
    (public / "extra.txt").write_text("unrelated")
    assert build(True) == []
    assert (dist / "extra.txt").is_file()
    assert json.loads(manifest.read_text()) == initial
    plugin.write_text("v2")
    check_batch()
    # A newly imported file outside public/, src/routes and src/lib.
    dependency = app / "colors.js"
    entry.write_text('export { mount } from "../colors.js"')
    for color in ["text-red-600", "text-blue-700"]:
        dependency.write_text(f'export function mount() {{ document.body.className = "{color}" }}')
        js, css = build(True)
        assert "public/widget.js" in js and "src/label.ts" not in js, js
        assert css.startswith("tailwindcss "), css
        current = json.loads(manifest.read_text())
        assert current["tailwind"] != initial["tailwind"]
        assert current["public/widget.js"] != initial["public/widget.js"]
        assert "." + color in (assets / current["tailwind"]).read_text()
        assert color in (assets / current["public/widget.js"]).read_text()
        initial = current

    # Both entries now reach colors.js. A shared edit invalidates both.
    (app / "src/label.ts").write_text('import "../colors.js"; export const label: string = "underline";')
    js, css = build(True)
    assert "src/label.ts" in js and "public/widget.js" not in js, js
    dependency.write_text('export function mount() { document.body.className = "text-blue-700 italic" }')
    check_batch()
    page.write_text(page.read_text() + '<p class="font-bold">Extra</p>')
    css, = build(True)
    assert css.startswith("tailwindcss "), css
    (app / "src/tailwind.css").write_text('@import "tailwindcss" source(none);\n')
    js, css = build()
    assert "public/widget.js" in js and "src/label.ts" in js and css.startswith("tailwindcss ")
    final = json.loads(manifest.read_text())
    assert "underline" in (assets / final["src/label.ts"]).read_text()
    assert ".text-blue-700" in (assets / final["tailwind"]).read_text()
    html = (dist / "index.html").read_text()
    assert "/preview/_perk/" + final["tailwind"] in html
    entries = [js.read_text() for js in (assets / "assets").glob("*.js") if js.name in html]
    assert any("./_perk/" + final["public/widget.js"] in js and
               "./" + Path(final["src/label.ts"]).name in js for js in entries)
    print("Module processing, dependency rebuilds and production export passed")


if __name__ == "__main__":
    os.environ.setdefault("CARGO_TARGET_DIR", str(ROOT / "target"))
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp) / "hello", Path(sys.argv[1]).resolve())
