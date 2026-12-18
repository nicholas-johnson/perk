//! Exercise the prompts and the files written by the real generator.
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Workspace(PathBuf);

impl Workspace {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("perk-new-{label}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();
        Self(dir)
    }

    fn run(&self, args: &[&str], answers: &str, expected: i32) -> String {
        let mut child = Command::new(env!("CARGO_BIN_EXE_perk"))
            .arg("new")
            .args(args)
            .current_dir(&self.0)
            .env_remove("CI")
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(answers.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        let log = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(expected), "{log}");
        log
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn enter_keeps_the_existing_app_defaults() {
    let ws = Workspace::new("defaults");
    let log = ws.run(&["--interactive"], "\n\n\n\n", 0);
    assert!(log.contains("Project directory"));
    assert!(log.contains("Which starter?"));
    assert!(log.contains("static hosting"));
    assert!(log.contains("Enable Tailwind CSS"));
    assert!(ws.read("Cargo.toml").contains("\"my-app\""));
    assert!(ws.0.join("my-app/src/routes/hello.perk").is_file());
    assert!(!ws.0.join("my-app/package.json").exists());
    assert!(ws.read("my-app/perk.toml").contains("tailwind = false"));
}

#[test]
fn asks_for_a_package_name_when_the_directory_is_unsuitable() {
    let ws = Workspace::new("name");
    let log = ws.run(
        &[
            "--interactive",
            "--template",
            "app",
            "--static",
            "--tailwind",
        ],
        "My Project\n1bad\nmy-project\n",
        0,
    );
    assert_eq!(log.matches("Cargo package name?").count(), 2);
    assert!(log.contains("cd 'My Project'"));
    assert!(
        ws.read("My Project/Cargo.toml")
            .contains("name = \"my-project\"")
    );
}

#[test]
fn retries_bad_answers_and_enables_tailwind_on_a_static_site() {
    let ws = Workspace::new("static");
    let log = ws.run(
        &["--interactive"],
        ".\nsite\nunknown\n1\nY\nmaybe\nYes\n",
        0,
    );
    assert!(log.contains("not empty"));
    assert!(log.contains("number or name"));
    assert!(log.contains("yes or no"));
    assert!(log.contains("npm install"));
    let config = ws.read("site/perk.toml");
    assert!(config.contains("output = \"static\""));
    assert!(config.contains("tailwind = true"));
    assert!(ws.read("site/package.json").contains("@tailwindcss/cli"));
    assert!(
        ws.read("site/src/routes/layout.perk")
            .contains("hover:underline")
    );
    let workflow = ws.read("site/.github/workflows/pages.yml");
    assert!(workflow.find("npm install").unwrap() < workflow.find("cargo run").unwrap());
}

#[test]
fn flags_and_starters_skip_redundant_questions() {
    let ws = Workspace::new("choices");
    let blog = ws.run(
        &["journal", "--interactive", "--static", "--tailwind"],
        "blog\n",
        0,
    );
    assert!(!blog.contains("Dashboard"));
    assert!(!blog.contains("[y/N]"));
    assert!(
        ws.0.join("journal/src/routes/posts/first-light.perk")
            .is_file()
    );

    let dashboard = ws.run(
        &["team", "--interactive", "--template", "dashboard"],
        "n\n",
        0,
    );
    assert!(!dashboard.contains("Which starter?"));
    assert!(!dashboard.contains("static hosting"));
    assert!(dashboard.contains("Enable Tailwind CSS"));
    assert!(ws.read("team/perk.toml").contains("output = \"server\""));
    assert!(ws.0.join("team/src/routes/dashboard.perk").is_file());
}

#[test]
fn scripts_keep_their_defaults_and_explicit_flags() {
    let ws = Workspace::new("scripts");
    ws.run(&[], "", 2);
    ws.run(&["plain"], "", 0);
    assert!(ws.0.join("plain/src/routes/counter.perk").is_file());
    ws.run(&["posts", "-y", "--template", "blog"], "", 0);
    assert!(ws.read("posts/perk.toml").contains("output = \"static\""));
    assert!(
        !ws.read("posts/.github/workflows/pages.yml")
            .contains("npm install")
    );
}

#[test]
fn eof_and_invalid_combinations_leave_the_workspace_alone() {
    let ws = Workspace::new("cancel");
    let before = ws.read("Cargo.toml");
    let log = ws.run(&["demo", "--interactive"], "app\nno\n", 1);
    assert!(log.contains("cancelled"));
    ws.run(&["demo", "--interactive", "--yes"], "", 2);
    ws.run(
        &[
            "demo",
            "--interactive",
            "--static",
            "--template",
            "dashboard",
        ],
        "",
        2,
    );
    assert!(!ws.0.join("demo").exists());
    assert_eq!(ws.read("Cargo.toml"), before);
}
