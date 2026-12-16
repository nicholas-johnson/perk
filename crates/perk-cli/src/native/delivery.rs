//! Platform declarations for capabilities explicitly requested by the app.
//! Config validation limits all interpolated hosts and paths to safe ASCII.
use super::{Mode, Project, files, fill, remove, write};
use serde_json::Value;
use std::path::Path;

pub(super) fn entitlements(project: &Project, output: &Path) -> Result<&'static str, String> {
    let n = &project.config.native;
    let mut entries = String::new();
    if !n.link_hosts.is_empty() || n.auth_callback.is_some() {
        entries.push_str("<key>com.apple.developer.associated-domains</key>\n<array>\n");
        for host in n
            .link_hosts
            .iter()
            .map(String::as_str)
            .chain(n.callback_parts().map(|p| p.0))
        {
            entries.push_str(&format!("    <string>applinks:{host}</string>\n"));
        }
        entries.push_str("</array>\n");
    }
    if n.push_action.is_some() {
        let environment = if project.mode == Mode::Run {
            "development"
        } else {
            "production"
        };
        entries.push_str(&format!(
            "<key>aps-environment</key>\n<string>{environment}</string>\n"
        ));
    }
    if entries.is_empty() {
        remove(output)?;
        return Ok("");
    }
    write(output,format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n{entries}</dict></plist>\n").as_bytes())?;
    Ok("\n\t\t\t\tCODE_SIGN_ENTITLEMENTS = App/Perk.entitlements;")
}

pub(super) fn manifest(project: &Project, icon: &str) -> String {
    let n = &project.config.native;
    let mut links = String::new();
    // Separate filters prevent Android from combining the callback path
    // with authorities declared for ordinary content.
    for (host, path) in n
        .link_hosts
        .iter()
        .map(|h| (h.as_str(), ""))
        .chain(n.callback_parts())
    {
        let path = if path.is_empty() {
            String::new()
        } else {
            format!(r#" android:path="{path}""#)
        };
        links.push_str(&format!(
            r#"
            <intent-filter android:autoVerify="true">
                <action android:name="android.intent.action.VIEW" />
                <category android:name="android.intent.category.DEFAULT" />
                <category android:name="android.intent.category.BROWSABLE" />
                <data android:scheme="https" android:host="{host}"{path} />
            </intent-filter>"#
        ));
    }
    let (permissions, services) = if n.push_action.is_some() {
        (
            r#"
    <uses-permission android:name="android.permission.POST_NOTIFICATIONS" />"#,
            r#"
        <meta-data android:name="firebase_messaging_auto_init_enabled" android:value="false" />
        <meta-data android:name="firebase_analytics_collection_enabled" android:value="false" />
        <service android:name="dev.perk.ui.PerkMessagingService" android:exported="false">
            <intent-filter>
                <action android:name="com.google.firebase.MESSAGING_EVENT" />
            </intent-filter>
        </service>"#,
        )
    } else {
        ("", "")
    };
    let launch = if !links.is_empty() || n.push_action.is_some() {
        r#" android:launchMode="singleTop""#
    } else {
        ""
    };
    fill(
        files::ANDROID_MANIFEST,
        &[
            ("icon", icon),
            ("links", &links),
            ("permissions", permissions),
            ("services", services),
            ("launch", launch),
        ],
    )
}

// Only copy the public Android app identifiers used by Firebase Messaging.
// Reject unrelated app configurations and do not bundle the source file.
pub(super) fn messaging(project: &Project, output: &Path) -> Result<(), String> {
    if project.config.native.push_action.is_none() {
        return remove(output);
    }
    let path = project.crate_dir.join("android/google-services.json");
    let data = std::fs::read(&path)
        .map_err(|e| format!("Android push requires {}: {e}", path.display()))?;
    let config: Value =
        serde_json::from_slice(&data).map_err(|e| format!("invalid {}: {e}", path.display()))?;
    let client = config["client"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| c["client_info"]["android_client_info"]["package_name"] == project.id)
        .ok_or_else(|| {
            format!(
                "{} has no Android client for {}",
                path.display(),
                project.id
            )
        })?;
    let mut xml = String::from("<resources>\n");
    for (key, value) in [
        ("google_app_id", &client["client_info"]["mobilesdk_app_id"]),
        ("google_api_key", &client["api_key"][0]["current_key"]),
        (
            "gcm_defaultSenderId",
            &config["project_info"]["project_number"],
        ),
        ("project_id", &config["project_info"]["project_id"]),
    ] {
        let text = value
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-:.".contains(&b))
            })
            .ok_or_else(|| format!("missing or invalid {key} in {}", path.display()))?;
        xml.push_str(&format!(
            "  <string name=\"{key}\" translatable=\"false\">{text}</string>\n"
        ));
    }
    xml.push_str("</resources>\n");
    write(output, xml.as_bytes())
}

#[cfg(test)]
pub(super) fn sample(test: &str) -> Project {
    let mut project = Project::sample(test, Mode::Run);
    project.config = perk_compiler::FileConfig::parse(
        r#"
        [native]
        tabs = [{ label = "Home", path = "/" }, { label = "More", path = "/more" }]
        link_hosts = ["example.com"]
        auth_start = "/start"
        auth_finish = "/exchange"
        auth_callback = "https://auth.example.com/callback"
        push_action = "/devices"
        android_keystore = "never-bundle.jks"
    "#,
        "test",
    )
    .unwrap();
    let settings: Value = serde_json::from_str(&project.settings("https://example.com")).unwrap();
    assert_eq!(settings["tabs"][1]["path"], "/more");
    assert_eq!(
        settings["auth_callback"],
        "https://auth.example.com/callback"
    );
    assert_eq!(settings["link_hosts"][0], "example.com");
    assert_eq!(settings["push_action"], "/devices");
    assert!(settings.get("android_keystore").is_none());
    project
}
