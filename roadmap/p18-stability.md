# P18 · 1.0 stability

[Roadmap](README.md) · [Compatibility policy and migration guide](../site/src/routes/docs/compatibility.md)

The 1.0 freeze applies to the documented application interfaces in the policy. Perk is still on 0.x. Changes to those interfaces need a compatibility test and a migration note before release. Keep earlier fixtures unchanged when adding a replacement.

## Release checks

The [release workflow](../.github/workflows/release.yml) prepares the version and dependency lock once. Each job in the [checks workflow](../.github/workflows/pages.yml) applies that patch to the triggering revision. Publication uses the same patch only after the checks pass. Pull requests and standalone checks use the checked-out version. For a manual release, run the checks on the versioned commit before publishing it.

Use a checkout containing the tags `v0.11.0`, `v0.12.0`, `v0.13.0`, `v0.14.0`, `v0.15.0` and `v0.16.0`. Run the following from the repository root with stable Rust and Python 3. On Apple silicon, use native Python and Xcode tools.

```sh
cargo test --locked --workspace
python3 .github/scripts/candidate.py
cargo run --locked --release -p site -- build site/dist
```

- The package check selects every publishable workspace member and checks that internal version requirements agree. It unpacks the Cargo archives in a temporary directory and patches registry resolution to those sources. This tests unpublished versions without uploading anything. A metadata check rejects a second copy of a Perk crate.
- The CLI installs into an empty prefix and creates a fresh application. The check also reads the original Todos, Account Demo and Navigation projects from all six tags. It replaces their checkout paths with the candidate version and regenerates the consumer lock. Templates, tests, Rust sources and configuration remain unchanged. Each project runs through the installed CLI and locked Rust tests. Account Demo also exports its article from a release binary.
- The site build compiles complete examples and checks internal links. The browser, Redis, iOS simulator and Android jobs cover other targets. Android signs the release bundle with a disposable key.

## Rollback on macOS

```sh
sh .github/scripts/macos.sh
python3 .github/scripts/rollback.py
```

The rollback test runs separately for 0.12.0 and 0.16.0. For each release it compiles the tagged Swift client and runs the released and candidate Rust servers in turn against a temporary session store. An app reporting version 1.0 signs in on the previous server. Its persisted token must still read the account on the candidate. Raising the minimum to 1.1 must reject both reads and logout with an update response. Lowering it must restore access. The old server must still read the file. After logout on the candidate, replaying the old token on the previous server must fail.

## Remaining release risks

These checks cover representative consumers, one historical Swift client and file-backed sessions. They cannot establish compatibility for every Rust API, Kotlin release, Redis upgrade or application database migration. Add a fixture before changing any of those formats. Keep historical tags available and review the baseline list at each minor release.

The Mac builds are locally signed. CI exercises iOS in the simulator. A distribution-signed iOS archive, physical-device checks, store transactions and the manual accessibility checks in [P17.1](p17-1-production-readiness.md) still require separate release evidence. Record the revision, toolchains, results and any accepted exceptions before announcing 1.0.
