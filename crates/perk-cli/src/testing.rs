//! Adapt the shared CLI package selector and process handling to Perk Test.
use crate::{CliError, cargo};
use perk_test::Runner;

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
    let runner = Runner::new(app.dir(), &app.package, &app.target).map_err(|e| e.to_string())?;
    let mut node = match command {
        "test" => runner.test(),
        "coverage" => runner.coverage(),
        "browser" => runner.browser(),
        _ => return Err(CliError::Usage(format!("unknown test command `{command}`"))),
    }
    .map_err(|e| e.to_string())?;
    node.args(args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(format!("starting Node.js: {}", node.exec()).into())
    }
    #[cfg(not(unix))]
    if node
        .status()
        .map_err(|e| format!("starting Node.js: {e}"))?
        .success()
    {
        Ok(())
    } else {
        Err("tests failed".to_string().into())
    }
}
