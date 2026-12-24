"""Exercise the previous Swift client and Rust server against a candidate on macOS."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
TAGS = ("v0.12.0", "v0.16.0")


def exercise(server, client, state, action, minimum="1.0"):
    print(server, action, minimum, flush=True)
    env = {"PATH": "", "PERK_NATIVE_MIN_VERSION": minimum}
    with subprocess.Popen([server, "serve", "127.0.0.1:0"], cwd=state, env=env,
                          stdout=subprocess.PIPE, text=True) as process:
        try:
            line = process.stdout.readline().strip()
            if not line.startswith("listening on http://127.0.0.1:"):
                raise RuntimeError("Account demo did not start")
            subprocess.run([client, line.split()[-1], action], check=True, cwd=state, timeout=30)
        finally:
            process.terminate()
            process.wait(timeout=10)


def main(work, tag):
    old = work / "previous"
    old.mkdir()
    subprocess.run(["tar", "-x", "-C", old], check=True,
                   input=subprocess.check_output(["git", "archive", tag], cwd=ROOT))
    core = old / "crates/perk-cli/native/ios/Sources/PerkCore"
    client = work / "installed-client"
    subprocess.run(["xcrun", "swiftc", "-whole-module-optimization", "-parse-as-library", "-D", "PERK_WEB",
                    *sorted(core.glob("*.swift")), ROOT / ".github/scripts/compatibility.swift",
                    "-o", client], check=True)
    # Separate build trees prevent Cargo from reusing an example from the other revision.
    for directory, label in [(old, "old-server"), (ROOT, "candidate")]:
        target = ROOT / "target" / "compatibility" / (tag if label == "old-server" else label)
        subprocess.run(["cargo", "build", "--locked", "-p", "account-demo", "--target-dir", target],
                       env=dict(os.environ, CARGO_PROFILE_DEV_DEBUG="0"), cwd=directory, check=True)
        shutil.copy2(target / "debug/account-demo", work / label)
    before, after = work / "old-server", work / "candidate"
    exercise(before, client, work, "login")
    exercise(after, client, work, "read")
    exercise(after, client, work, "reject", "1.1")
    exercise(after, client, work, "read")
    exercise(before, client, work, "read")
    exercise(after, client, work, "logout")
    exercise(before, client, work, "revoked")


if __name__ == "__main__":
    for tag in TAGS:
        with tempfile.TemporaryDirectory(prefix="perk-rollback-") as directory:
            main(Path(directory).resolve(), tag)
