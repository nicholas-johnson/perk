macro_rules! assets {
    ($($name:literal),*) => { &[$(($name,include_str!(concat!("../runner/", $name)))),*] };
}
pub(super) const FILES: &[(&str, &str)] = assets!(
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
