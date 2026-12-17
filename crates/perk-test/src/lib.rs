//! Run the same test engine as `perk test` without installing the Perk CLI.
//!
//! The runner returns standard library commands so the caller controls arguments,
//! environment, output capture and process lifetime. Node.js and npm are only
//! needed when preparing or running a command.
//!
//! ```no_run
//! use perk_test::Runner;
//!
//! let app = Runner::new("examples/hello", "hello", "target")?;
//! let status = app.test()?.args(["--coverage", "--filter", "Counter"]).status()?;
//! assert!(status.success());
//! let missed = app.coverage()?.args(["--uncovered", "--json"]).output()?;
//! assert!(missed.status.success());
//! println!("{}", String::from_utf8_lossy(&missed.stdout));
//! # Ok::<(), std::io::Error>(())
//! ```

mod assets;

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

/// Default YAML scenario for new applications.
pub const STARTER_TEST: &str = include_str!("../runner/home.test.yaml");
/// JSON Schema for Perk YAML scenarios.
pub const SCHEMA: &str = include_str!("../runner/schema.json");

/// A Cargo application and the directory where Perk Test keeps tools and results.
#[derive(Debug, Clone)]
pub struct Runner {
    app: PathBuf,
    package: String,
    root: PathBuf,
}

impl Runner {
    /// Select an app by its crate directory and Cargo package name. Pass Cargo's
    /// target directory as the last argument. Relative paths resolve against
    /// the caller's working directory, even when the command runs elsewhere.
    pub fn new(app: impl AsRef<Path>, package: &str, target: impl AsRef<Path>) -> io::Result<Self> {
        if package.is_empty()
            || !package
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid Cargo package name",
            ));
        }
        Ok(Self {
            app: std::path::absolute(app)?,
            package: package.to_owned(),
            root: std::path::absolute(target)?.join("perk-test"),
        })
    }

    /// Location of this application's reports, traces and generated tests.
    pub fn results_dir(&self) -> PathBuf {
        self.root.join("results").join(&self.package)
    }

    /// Prepare a test command. Add `--ui`, `mcp`, `validate` or other test arguments
    /// using [Command::arg] or [Command::args].
    pub fn test(&self) -> io::Result<Command> {
        self.command("test")
    }

    /// Prepare a command for reading the last coverage report.
    pub fn coverage(&self) -> io::Result<Command> {
        self.command("coverage")
    }

    /// Prepare a persistent browser action such as `open /`, `snapshot` or `close`.
    pub fn browser(&self) -> io::Result<Command> {
        self.command("browser")
    }

    fn command(&self, action: &str) -> io::Result<Command> {
        let cache = self.cache();
        let dir = cache.join("perk-test");
        if !dir.is_dir() {
            self.install(&dir)
                .map_err(|e| io::Error::new(e.kind(), format!("preparing Perk Test: {e}")))?;
        }
        let mut node = Command::new("node");
        node.arg(dir.join("cli.cjs"))
            .arg(action)
            .current_dir(&self.app)
            .env("NODE_PATH", cache)
            .env("PERK_PACKAGE", &self.package)
            .env("PERK_RESULTS", self.results_dir());
        Ok(node)
    }

    fn cache(&self) -> PathBuf {
        let mut hash = DefaultHasher::new();
        assets::FILES.hash(&mut hash);
        self.root.join(format!("{:x}", hash.finish()))
    }

    // Publish a complete installation atomically. Multiple threads or processes
    // can prepare commands for different packages in one target directory.
    fn install(&self, dir: &Path) -> io::Result<()> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        fs::create_dir_all(&self.root)?;
        let tmp = loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = self
                .root
                .join(format!("install-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let result = install_into(&tmp, dir);
        if result.is_err() {
            let _ = fs::remove_dir_all(&tmp);
        }
        result
    }
}

fn install_into(tmp: &Path, dir: &Path) -> io::Result<()> {
    for (file, source) in assets::FILES {
        fs::write(tmp.join(file), source)?;
    }
    let status = Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" })
        .args([
            "ci",
            "--ignore-scripts",
            "--no-audit",
            "--no-fund",
            "--prefer-offline",
        ])
        .current_dir(tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .map_err(|e| io::Error::new(e.kind(), format!("starting npm: {e}")))?;
    if !status.success() {
        return Err(io::Error::other(format!("npm ci failed with {status}")));
    }
    fs::create_dir_all(dir.parent().unwrap())?;
    match fs::rename(tmp, dir) {
        Err(_) if dir.is_dir() => fs::remove_dir_all(tmp),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_cannot_escape_results_directory() {
        for name in ["", "..", "../other", "/absolute", "a/b", "a\\b"] {
            assert_eq!(
                Runner::new(".", name, "target").unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }

    #[test]
    fn cached_commands_share_tools_and_isolate_app_results() -> io::Result<()> {
        let tmp = std::env::temp_dir().join(format!("perk-test-commands-{}", std::process::id()));
        fs::create_dir(&tmp)?;
        let app = Runner::new("example", "my-app", &tmp)?;
        let other = Runner::new("other", "other", &tmp)?;
        assert_eq!(app.cache(), other.cache());
        assert_ne!(app.results_dir(), other.results_dir());
        let tools = app.cache().join("perk-test");
        fs::create_dir_all(&tools)?;
        for (action, command) in [
            ("test", app.test()?),
            ("coverage", app.coverage()?),
            ("browser", app.browser()?),
        ] {
            assert_eq!(command.get_program(), "node");
            assert_eq!(
                command.get_current_dir(),
                Some(std::path::absolute("example")?.as_path())
            );
            let mut args = command.get_args();
            assert_eq!(args.next(), Some(tools.join("cli.cjs").as_os_str()));
            assert_eq!(args.next(), Some(action.as_ref()));
            assert_eq!(args.next(), None);
            let env = command
                .get_envs()
                .collect::<std::collections::HashMap<_, _>>();
            assert_eq!(
                env[std::ffi::OsStr::new("PERK_PACKAGE")],
                Some("my-app".as_ref())
            );
            assert_eq!(
                env[std::ffi::OsStr::new("PERK_RESULTS")],
                Some(tmp.join("perk-test/results/my-app").as_os_str())
            );
        }
        fs::remove_dir_all(tmp)
    }
}
