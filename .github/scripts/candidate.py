"""Package the candidate, install it in isolation and upgrade tagged applications."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
BASELINES = ("v0.11.0", "v0.12.0", "v0.13.0", "v0.14.0", "v0.15.0", "v0.16.0")
APPS = {"todos": "todos", "account-demo": "account-demo", "navigation": "navigation-demo"}


def run(*args, cwd=ROOT):
    print("+", *args, flush=True)
    subprocess.run(args, cwd=cwd, check=True)


def metadata(path):
    return json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version=1", "--no-deps"], cwd=path))


def main(work):
    info = metadata(ROOT)
    packages = {p["name"]: p for p in info["packages"] if p["publish"] != []}
    version = packages["perk"]["version"]
    for name, package in packages.items():
        if package["version"] != version:
            raise SystemExit(f"{name} does not match {version}")
        for dep in package["dependencies"]:
            if dep["name"] in packages and dep["req"] != "^" + version:
                raise SystemExit(f"{name} has an out-of-step dependency on {dep['name']}")
    target = Path(info["target_directory"])
    flags = [flag for name in packages for flag in ("-p", name)]
    # Compile the extracted packages together below, including dependencies
    # that have not yet been uploaded to the registry.
    run("cargo", "package", "--locked", "--allow-dirty", "--no-verify", *flags)
    host = subprocess.check_output(["rustc", "-vV"], text=True).split("host: ")[1].splitlines()[0]
    members = []
    for name in packages:
        member = f"{name}-{version}"
        run("tar", "-xzf", target / "package" / (member + ".crate"), "-C", work)
        members.append(member)
    env_target = target / "candidate"
    os.environ["CARGO_TARGET_DIR"] = str(env_target)
    os.environ["CARGO_PROFILE_DEV_DEBUG"] = "0"
    # Only unpacked sources are visible to the consumer workspace. Keep the
    # registry requirements from the archives and override their location.
    manifest = work / "Cargo.toml"
    patches = "".join(f'{name} = {{ path = "{name}-{version}" }}\n' for name in packages)
    def workspace():
        manifest.write_text('[workspace]\nresolver = "3"\nmembers = ' + json.dumps(members)
            + '\n[workspace.package]\nedition = "2024"\nversion = "0.1.0"\nlicense = "MIT OR Apache-2.0"\n'
            + '[patch.crates-io]\n' + patches)
    workspace()
    shutil.copy(ROOT / "Cargo.lock", work)
    run("cargo", "update", "--workspace", cwd=work)
    run("cargo", "build", "--workspace", "--locked", cwd=work)
    install = work / "install"
    run("cargo", "install", "--debug", "--locked", "--path", f"perk-cli-{version}", "--root", install, cwd=work)
    cli = install / "bin/perk"
    if subprocess.check_output([cli, "--version"], text=True).strip() != "perk " + version:
        raise SystemExit("wrong installed CLI")
    # Generate outside the workspace so the default registry dependency is tested.
    with tempfile.TemporaryDirectory() as clean:
        run(cli, "new", "fresh", "--yes", cwd=clean)
        shutil.move(str(Path(clean) / "fresh"), work / "fresh")
    members.append("fresh")
    for tag in BASELINES:
        # Different source paths keep build-script fingerprints separate even
        # when the tagged files have older timestamps than the build cache.
        base = work / tag
        base.mkdir()
        sources = [f"examples/{app}" for app in APPS]
        archive = subprocess.check_output(["git", "archive", tag, *sources], cwd=ROOT)
        subprocess.run(["tar", "-x", "-C", base], input=archive, check=True)
        fixtures = [f"{tag}/{source}" for source in sources]
        members.extend(fixtures)
        workspace()
        # Replace the checkout-relative dependencies with the candidate
        # requirement. No changes to templates, build scripts or Rust sources.
        for member in fixtures:
            path = work / member / "Cargo.toml"
            text = path.read_text()
            for crate in ("perk", "perk-compiler"):
                text = text.replace('{ path = "../../crates/' + crate + '" }', f'"={version}"')
            path.write_text(text)
        run("cargo", "update", "--workspace", cwd=work)
        graph = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version=1", "--filter-platform", host], cwd=work))
        for p in graph["packages"]:
            if p["name"] in packages and Path(p["manifest_path"]).parent != work / f"{p['name']}-{version}":
                raise SystemExit(f"resolved a non-candidate {p['name']}")
        for app in ("fresh", *APPS.values()):
            run(cli, "check", "-p", app, cwd=work)
            run("cargo", "test", "--locked", "-p", app, cwd=work)
        run("cargo", "build", "--locked", "--release", "-p", "account-demo", cwd=work)
        run(env_target / "release/account-demo", "build", base / "dist", cwd=work)
        if not (base / "dist/article/index.html").is_file():
            raise SystemExit("missing prerendered article")
        print(f"{tag} -> {version} passed", flush=True)
        del members[-len(fixtures):]


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="perk-candidate-") as directory:
        main(Path(directory).resolve())
