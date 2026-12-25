#!/usr/bin/env bash
# Select a version without creating any refs. Checks and publication must
# either both use the checked-in tree or both apply the same version patch.
set -euo pipefail
current=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
base=$(git describe --tags --match 'v[0-9]*' --abbrev=0)

if [[ $(git tag --points-at HEAD --list "v$current") == "v$current" ]]; then
    echo "HEAD is already tagged v$current. Skipping release."
    exit 0
fi

if [[ "$base" != "v$current" ]]; then
    # The maintainer chose an explicit version. Test that commit unchanged.
    python3 - "$base" "$current" <<'PY'
import re
import sys
base, version = sys.argv[1:]
if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version) or (
    tuple(map(int, version.split("."))) <= tuple(map(int, base[1:].split(".")))
):
    sys.exit(f"Expected a new workspace version after {base}, got {version}")
PY
    echo "version=$current" >> "$GITHUB_OUTPUT"
    echo "Checking the explicit version $current"
    exit 0
fi

# A docs push may supersede a pending crate push. Check the whole diff.
if [[ "$GITHUB_EVENT_NAME" == push ]] && git diff --quiet "$base" HEAD -- crates/ Cargo.toml; then
    echo "No crate changes since $base."
    exit 0
fi

IFS=. read -r major minor patch <<< "$current"
next="$major.$minor.$((patch + 1))"
sed "s/^version = \"$current\"$/version = \"$next\"/" Cargo.toml > "$RUNNER_TEMP/Cargo.toml"
mv "$RUNNER_TEMP/Cargo.toml" Cargo.toml
python3 .github/scripts/sync-versions.py
cargo update --workspace
git diff --binary > "$RUNNER_TEMP/version.patch"
echo "version=$next" >> "$GITHUB_OUTPUT"
echo "patch=true" >> "$GITHUB_OUTPUT"
echo "Checking the automatic patch $current -> $next"
