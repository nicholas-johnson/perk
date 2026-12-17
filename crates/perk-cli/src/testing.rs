//! Install a content-addressed copy of the test tooling outside the app sources.
use crate::{CliError, cargo};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    process::{Command, Stdio},
};

pub const USAGE: &str =
    "usage: perk test [-p package] [--url origin] [--browser chromium|firefox|webkit]
          [--timeout ms] [--headed] [--filter regex] [--failed] [--json] [--watch] [--debug]
          [--coverage] [--ui] [--mode browser|no-js|server] [--list] [--update-snapshots]
       perk test --platform ios|android --device <udid-or-serial>
       perk test init|validate|convert|install|mcp|record|inspect|snapshot
       perk browser open|snapshot|click|fill|expect|press|console|network|screenshot|record|save|close
       perk coverage [--json] [--uncovered] [--open] [--baseline report.json] [--changed ref]
       perk coverage --platform ios|android [--json]
";

macro_rules! assets {
    ($($name:literal),*) => { &[$(($name,include_str!(concat!("../testing/", $name)))),*] };
}
const FILES: &[(&str, &str)] = assets!(
    "package.json",
    "package-lock.json",
    "index.cjs",
    "index.d.ts",
    "session.cjs",
    "coverage.cjs",
    "fixtures.cjs",
    "native.cjs",
    "assertions.cjs",
    "browser.cjs",
    "reports.cjs",
    "diagnostics.cjs",
    "harness.cjs",
    "harness.html",
    "mcp.cjs",
    "cli.cjs",
    "steps.cjs",
    "schema.json",
    "config.cjs",
    "home.test.yaml"
);

pub fn main(command: &str, mut args: Vec<String>) -> Result<(), CliError> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Err(CliError::Help);
    }
    let package = if let Some(i) = args.iter().position(|a| a == "-p" || a == "--package") {
        args.remove(i);
        if i >= args.len() {
            return Err(CliError::Usage("missing package".into()));
        }
        Some(args.remove(i))
    } else {
        None
    };
    let app = cargo::app(package.as_deref())?;
    let mut hash = DefaultHasher::new();
    FILES.hash(&mut hash);
    let root = app.target.join("perk-test");
    let cache = root.join(format!("{:x}", hash.finish()));
    let dir = cache.join("perk-test");
    let io = |e: std::io::Error| format!("preparing test tools: {e}");
    if !dir.exists() {
        let tmp = root.join(format!("install-{}", std::process::id()));
        fs::create_dir_all(&tmp).map_err(io)?;
        for (file, source) in FILES {
            fs::write(tmp.join(file), source).map_err(io)?;
        }
        let status = Command::new("npm")
            .args([
                "ci",
                "--ignore-scripts",
                "--no-audit",
                "--no-fund",
                "--prefer-offline",
            ])
            .current_dir(&tmp)
            .stdout(Stdio::null())
            .status()
            .map_err(|e| format!("starting npm: {e}"))?;
        if !status.success() {
            return Err("npm ci failed for perk-test".to_owned().into());
        }
        fs::create_dir_all(&cache).map_err(io)?;
        if let Err(err) = fs::rename(&tmp, &dir) {
            if !dir.exists() {
                return Err(io(err).into());
            }
            let _ = fs::remove_dir_all(tmp);
        }
    }
    let mut node = Command::new("node");
    node.arg(dir.join("cli.cjs"))
        .arg(command)
        .args(args)
        .current_dir(app.dir())
        .env("NODE_PATH", cache)
        .env("PERK_PACKAGE", &app.package)
        .env("PERK_RESULTS", root.join("results").join(&app.package));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(format!("starting Node.js: {}", node.exec()).into())
    }
    #[cfg(not(unix))]
    if node.status().map_err(io)?.success() {
        Ok(())
    } else {
        Err("tests failed".to_string().into())
    }
}
