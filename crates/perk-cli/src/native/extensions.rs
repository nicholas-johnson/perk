//! Compile-time registration. The server never selects a class or supplies
//! code. Only literal declarations in bundled screens contribute sources.
use super::Project;
use perk_compiler::{NativeContract, NativeType};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) enum Target {
    Ios,
    Android,
}

pub(super) struct Extensions {
    files: Vec<(String, String)>,
    pub permissions: String,
}

fn visit(node: &Value, contracts: &mut BTreeMap<String, NativeContract>) -> Result<(), String> {
    match node {
        Value::Object(fields) => {
            if node["widget"] == "NativeView" && fields.contains_key("attrs") {
                let literal = |name: &str| node["attrs"][name]["lit"].as_str().unwrap_or("");
                let c =
                    NativeContract::parse(literal("name"), literal("props"), literal("events"))?;
                let key = c.name.to_ascii_lowercase();
                if contracts.get(&key).is_some_and(|prev| prev != &c) {
                    return Err(format!(
                        "conflicting NativeView declarations for {}",
                        c.name
                    ));
                }
                contracts.insert(key, c);
            }
            for child in fields.values() {
                visit(child, contracts)?;
            }
        }
        Value::Array(items) => {
            for child in items {
                visit(child, contracts)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn read(dir: &Path, name: &str) -> Result<String, String> {
    let path = dir.join(name);
    if dir.is_symlink() || path.is_symlink() || !path.is_file() {
        return Err(format!(
            "expected a regular NativeView source at {}",
            path.display()
        ));
    }
    std::fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))
}

impl Extensions {
    pub fn prepare(project: &Project, target: Target) -> Result<Self, String> {
        let screens: Value = serde_json::from_str(&project.screens)
            .map_err(|e| format!("reading screens.json: {e}"))?;
        let mut contracts = BTreeMap::new();
        for screen in screens["screens"].as_array().into_iter().flatten() {
            visit(&screen["document"]["tree"], &mut contracts)?;
        }
        visit(&screens["not_found"]["tree"], &mut contracts)?;
        let (platform, ext, permissions, template) = match target {
            Target::Ios => (
                "ios",
                "swift",
                "Info.fragment.xml",
                include_str!("../../native/ios/Sources/PerkUI/NativeViews.swift"),
            ),
            Target::Android => (
                "android",
                "kt",
                "Manifest.fragment.xml",
                include_str!("../../native/android/ui/src/main/kotlin/dev/perk/ui/NativeViews.kt"),
            ),
        };
        let dir = project.crate_dir.join("native").join(platform);
        let mut files = Vec::new();
        let mut types = String::new();
        let mut cases = String::new();
        for c in contracts.values() {
            let name = format!("{}.{ext}", c.name);
            files.push((format!("AppView_{name}"), read(&dir, &name)?));
            match target {
                Target::Ios => swift(c, &mut types, &mut cases),
                Target::Android => kotlin(c, &mut types, &mut cases),
            }
        }
        let permissions = if !contracts.is_empty() && dir.join(permissions).exists() {
            read(&dir, permissions)?
        } else {
            String::new()
        };
        files.push((
            format!("NativeViews.{ext}"),
            template
                .replace("// App input types", &types)
                .replace("// App registrations", &cases),
        ));
        Ok(Self { files, permissions })
    }

    pub fn install<'a>(&'a self, ui: &mut Vec<(&'a str, &'a str)>) {
        ui.retain(|(name, _)| !matches!(*name, "NativeViews.kt" | "NativeViews.swift"));
        ui.extend(
            self.files
                .iter()
                .map(|(name, source)| (name.as_str(), source.as_str())),
        );
    }
}

fn scalar(t: NativeType, boolean: &'static str) -> (&'static str, &'static str) {
    match t {
        NativeType::Boolean => (boolean, "bool"),
        NativeType::Number => ("Double", "number"),
        NativeType::String => ("String", "string"),
    }
}

fn swift(c: &NativeContract, types: &mut String, cases: &mut String) {
    let name = &c.name;
    types.push_str(&format!("struct Perk{name} {{\n"));
    let mut args = Vec::new();
    let mut checks = Vec::new();
    for (key, t) in &c.props {
        let (ty, field) = scalar(*t, "Bool");
        types.push_str(&format!("    let prop_{key}: {ty}\n"));
        checks.push(format!(
            "let prop_{key} = w.attrs[\"value-{key}\"]?.{field}"
        ));
        args.push(format!("prop_{key}: prop_{key}"));
    }
    for (key, t) in &c.events {
        let (ty, _) = scalar(*t, "Bool");
        types.push_str(&format!("    let on_{key}: @MainActor ({ty}) -> Void\n"));
        args.push(format!("on_{key}: {{ emit(\"{key}\", String($0)) }}"));
    }
    types.push_str("}\n");
    cases.push_str(&format!("case \"{name}\":\n"));
    let view = format!("{name}(input: Perk{name}({}))", args.join(", "));
    if checks.is_empty() {
        cases.push_str(&format!("            {view}\n"));
    } else {
        cases.push_str(&format!(
            "            if {} {{ {view} }} else {{ Text(\"Invalid {name} properties\") }}\n",
            checks.join(", ")
        ));
    }
}

fn kotlin(c: &NativeContract, types: &mut String, cases: &mut String) {
    let name = &c.name;
    types.push_str(&format!("internal class Perk{name}(\n"));
    let mut args = Vec::new();
    let mut checks = Vec::new();
    cases.push_str(&format!("\"{name}\" -> {{\n"));
    for (key, t) in &c.props {
        let (ty, field) = scalar(*t, "Boolean");
        types.push_str(&format!("    val prop_{key}: {ty},\n"));
        cases.push_str(&format!(
            "                val prop_{key} = w.attrs[\"value-{key}\"]?.{field}\n"
        ));
        checks.push(format!("prop_{key} != null"));
        args.push(format!("prop_{key}"));
    }
    for (key, t) in &c.events {
        let (ty, _) = scalar(*t, "Boolean");
        types.push_str(&format!("    val on_{key}: ({ty}) -> Unit,\n"));
        let value = if *t == NativeType::String {
            "it"
        } else {
            "it.toString()"
        };
        args.push(format!("{{ emit(\"{key}\", {value}) }}"));
    }
    types.push_str(")\n");
    let view = format!("{name}(Perk{name}({}))", args.join(", "));
    if checks.is_empty() {
        cases.push_str(&format!("                {view}\n"));
    } else {
        cases.push_str(&format!(
            "                if ({}) {view} else Text(\"Invalid {name} properties\")\n",
            checks.join(" && ")
        ));
    }
    cases.push_str("            }\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{Mode, android, ios};
    use serde_json::json;

    #[test]
    fn registration_is_closed_and_consistent() {
        let widget = |name: &str, ty: &str| {
            json!({
                "widget":"NativeView","attrs":{"name":{"lit":name},"events":{"lit":format!("change:{ty}")}}
            })
        };
        let mut all = BTreeMap::new();
        visit(&widget("Dial", "number"), &mut all).unwrap();
        visit(&widget("Dial", "number"), &mut all).unwrap();
        assert_eq!(all.len(), 1);
        assert!(visit(&widget("Dial", "string"), &mut all).is_err());
        assert!(visit(&widget("DIAL", "number"), &mut all).is_err());
        assert!(visit(&widget("../Dial", "number"), &mut all).is_err());
        assert!(visit(&widget("Dial", "Double) {}"), &mut all).is_err());

        let mut p = Project::sample("no-native-source", Mode::Run);
        p.crate_dir = p.dir.clone();
        p.screens = json!({"not_found":{"tree":[widget("Dial","number")]}}).to_string();
        assert!(
            Extensions::prepare(&p, Target::Ios)
                .err()
                .unwrap()
                .contains("Dial.swift")
        );
        assert!(
            Extensions::prepare(&p, Target::Android)
                .err()
                .unwrap()
                .contains("Dial.kt")
        );
    }

    #[test]
    fn mobile_capabilities_follow_installed_screens_and_are_removed_on_regeneration() {
        let mut p = Project::sample("mobile-optional", Mode::Run);
        p.crate_dir = p.dir.join("source");
        for widget in ["Camera", "Download", "Purchase", "RestorePurchases", "Text"] {
            let store = matches!(widget, "Purchase" | "RestorePurchases");
            let download = widget == "Download";
            let camera = widget == "Camera";
            p.screens = json!({"screens":[{"document":{"tree":[
                {"widget":"Screen", "children":[{"widget":widget,"attrs":{}}]}
            ]}}]}).to_string();
            let ios = ios::generate(&p, "https://example.test").unwrap();
            let android = android::generate(&p, "https://example.test", Path::new("/sdk")).unwrap().join("app");
            let swift = ios.join("Perk/Sources/PerkUI");
            let kotlin = android.join("src/main/kotlin/dev/perk/ui");
            let text = |file| std::fs::read_to_string(file).unwrap();
            let settings = text(ios.join("Perk/Package.swift"));
            let deps = text(android.join("build.gradle.kts"));
            let manifest = text(android.join("src/main/AndroidManifest.xml"));
            let dispatch = text(kotlin.join("Widgets.kt"));
            assert_eq!(manifest.contains("androidx.core.content.FileProvider"), camera);
            assert_eq!(android.join("src/main/res/xml/perk_camera.xml").exists(), camera);
            assert_eq!(settings.contains("PERK_STORE"), store);
            assert_eq!(settings.contains("PERK_DOWNLOAD"), download);
            assert_eq!(swift.join("DownloadWidget.swift").exists(), download);
            assert_eq!(swift.join("Purchases.swift").exists(), store);
            assert_eq!(deps.contains("com.android.billingclient:"), store);
            assert_eq!(kotlin.join("Purchases.kt").exists(), store);
            assert_eq!(kotlin.join("DownloadWidget.kt").exists(), download);
            assert_eq!(dispatch.contains("PurchaseWidget("), store);
            assert_eq!(dispatch.contains("DownloadWidget("), download);
        }
        std::fs::remove_dir_all(p.dir).unwrap();
    }

    #[test]
    fn generated_projects_register_only_referenced_native_views() {
        let mut p = Project::sample("native-view", Mode::Run);
        p.id = "dev.perk.controls".into();
        p.name = "Native Controls".into();
        p.crate_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native-controls");
        let cfg = perk_compiler::Config {
            routes_dir: p.crate_dir.join("src/routes"),
            out_dir: p.dir.join("out"),
            crate_dir: p.crate_dir.clone(),
            state_type: "crate::AppState".into(),
            sources_module: "crate::sources".into(),
            dev: false,
            tailwind: None,
            css_scope: true,
            static_output: false,
            render_markdown: None,
        };
        perk_compiler::compile_quiet(&cfg).unwrap();
        p.screens =
            std::fs::read_to_string(cfg.out_dir.join(perk_compiler::NATIVE_SCREENS)).unwrap();
        let server = "http://127.0.0.1:3037";
        let sdk = std::env::var_os("ANDROID_HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| "/opt/android".into());
        let ios = ios::generate(&p, server).unwrap();
        let android = android::generate(&p, server, &sdk)
            .unwrap()
            .join("app/src/main");
        let swift = ios.join("Perk/Sources/PerkUI");
        let kotlin = android.join("kotlin/dev/perk/ui");
        let info = ios.join("App/Info.plist");
        let manifest = android.join("AndroidManifest.xml");
        let text = |path: &Path| std::fs::read_to_string(path).unwrap();
        assert!(text(&info).contains("NSLocationWhenInUseUsageDescription"));
        assert!(text(&info).contains("UISupportedInterfaceOrientations~ipad"));
        assert!(text(&info).contains("UIInterfaceOrientationPortraitUpsideDown"));
        assert!(text(&manifest).contains("ACCESS_COARSE_LOCATION"));
        assert!(
            text(&swift.join("NativeViews.swift"))
                .contains("let on_reading: @MainActor (Double) -> Void")
        );
        assert!(text(&kotlin.join("NativeViews.kt")).contains("val on_reading: (Double) -> Unit"));
        for name in ["ComparisonBars", "Emphasis", "MapPin", "RingDrawing"] {
            assert!(swift.join(format!("AppView_{name}.swift")).is_file());
            assert!(kotlin.join(format!("AppView_{name}.kt")).is_file());
        }
        assert!(text(&info).contains("NSCameraUsageDescription"));
        for flag in ["PERK_CAMERA", "PERK_PLAYBACK", "PERK_PHOTO"] {
            assert!(text(&ios.join("Perk/Package.swift")).contains(flag));
        }
        assert!(swift.join("AppView_Accuracy.swift").is_file());
        assert!(kotlin.join("AppView_Accuracy.kt").is_file());
        // A non-local return from Compose's inline key block passes kotlinc
        // but produces invalid DEX. Guard the composable call instead.
        assert!(text(&kotlin.join("NativeViews.kt")).contains("if (prop_label != null) Accuracy("));
        assert!(!swift.join("WebSurface.swift").exists());
        assert!(!kotlin.join("WebWidget.kt").exists());
        p.screens = r#"{"v":1,"screens":[]}"#.into();
        ios::generate(&p, server).unwrap();
        android::generate(&p, server, &sdk).unwrap();
        assert!(!text(&info).contains("NSCameraUsageDescription"));
        assert!(!swift.join("AppView_Accuracy.swift").exists());
        assert!(!kotlin.join("AppView_Accuracy.kt").exists());
        assert!(!text(&info).contains("NSLocationWhenInUseUsageDescription"));
        assert!(!text(&manifest).contains("ACCESS_COARSE_LOCATION"));
        std::fs::remove_dir_all(p.dir).unwrap();
    }
}
