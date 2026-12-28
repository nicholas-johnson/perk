//! Compile-time registration. The server never selects a class or supplies
//! code. Only bundled declarations and explicit local support files contribute sources.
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

fn visit(node: &Value, contracts: &mut BTreeMap<String, (NativeContract, bool)>) -> Result<(), String> {
    match node {
        Value::Object(fields) => {
            let service = node["widget"] == "Service";
            if (service || node["widget"] == "NativeView") && fields.contains_key("attrs") {
                let literal = |name: &str| node["attrs"][name]["lit"].as_str().unwrap_or("");
                let c =
                    NativeContract::parse(literal("name"), literal("props"), literal("events"))?;
                let key = c.name.to_ascii_lowercase();
                if contracts.get(&key).is_some_and(|(prev, kind)| prev != &c || *kind != service) {
                    return Err(format!(
                        "conflicting NativeView declarations for {}",
                        c.name
                    ));
                }
                contracts.insert(key, (c, service));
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
        let mut services = String::new();
        let support = match target {
            Target::Ios => &project.config.native.ios_support,
            Target::Android => &project.config.native.android_support,
        };
        let mut names = std::collections::BTreeSet::new();
        for name in support {
            let stem = name.strip_suffix(&format!(".{ext}")).unwrap_or_default();
            if stem.is_empty()
                || !stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || dir.parent().is_some_and(Path::is_symlink)
            {
                return Err(format!(
                    "invalid {platform} support file {name:?}, use a .{ext} filename in native/{platform}"
                ));
            }
            let key = stem.to_ascii_lowercase();
            if contracts.contains_key(&key) || !names.insert(key) {
                return Err(format!("duplicate {platform} source file {name}"));
            }
            files.push((format!("AppSupport_{name}"), read(&dir, name)?));
        }
        for (c, service) in contracts.values() {
            let name = format!("{}.{ext}", c.name);
            let prefix = if *service { "AppService" } else { "AppView" };
            files.push((format!("{prefix}_{name}"), read(&dir, &name)?));
            let output = if *service { &mut services } else { &mut cases };
            match target {
                Target::Ios => swift(c, &mut types, output, *service),
                Target::Android => kotlin(c, &mut types, output, *service),
            }
        }
        let permissions = if (!contracts.is_empty() || !support.is_empty()) && dir.join(permissions).exists() {
            read(&dir, permissions)?
        } else {
            String::new()
        };
        files.push((
            format!("NativeViews.{ext}"),
            template
                .replace("// App actions", if names.contains("perkactions") { "configurePerkActions(app)" } else { "" })
                .replace("// App input types", &types)
                .replace("// App services", &services)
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

/// A native field's source type and conversions in the generated module.
/// The parser permits scalar fields, flat records, and lists of either.
struct Binding {
    ty: String,
    read: String,
    json: String,
    structured: bool,
}

fn binding(
    t: &NativeType,
    name: &str,
    input: &str,
    output: &str,
    swift: bool,
    types: &mut String,
) -> Binding {
    match t {
        NativeType::List(item) => {
            let b = binding(item, name, "item", "item", swift, types);
            let ty = if swift {
                format!("[{}]", b.ty)
            } else {
                format!("List<{}>", b.ty)
            };
            let read = if swift {
                format!("nativeList({input}) {{ item in {} }}", b.read)
            } else {
                format!("nativeList({input}) {{ item -> {} }}", b.read)
            };
            let json = if swift {
                format!("JSON.array({output}.map {{ item in {} }})", b.json)
            } else {
                format!("Json.Arr({output}.map {{ item -> {} }})", b.json)
            };
            Binding {
                ty,
                read,
                json,
                structured: true,
            }
        }
        NativeType::Record(fields) => {
            let mut decl = Vec::new();
            let mut checks = Vec::new();
            let mut args = Vec::new();
            let mut values = Vec::new();
            for (key, field) in fields {
                let prop = format!("field_{key}");
                let value = if swift {
                    format!("v?[\"{key}\"]")
                } else {
                    format!("v?.get(\"{key}\")")
                };
                let b = binding(field, name, &value, &prop, swift, types);
                if swift {
                    decl.push(format!("    let {prop}: {}", b.ty));
                    checks.push(format!("let {prop} = {}", b.read));
                    args.push(format!("{prop}: {prop}"));
                    values.push(format!("\"{key}\": {}", b.json));
                } else {
                    decl.push(format!("    val {prop}: {}", b.ty));
                    checks.push(format!(
                        "            val {prop} = {} ?: return null",
                        b.read
                    ));
                    args.push(prop);
                    values.push(format!("\"{key}\" to {}", b.json));
                }
            }
            if swift {
                types.push_str(&format!("struct {name} {{\n{}\n    static func read(_ v: JSON?) -> Self? {{\n        guard {} else {{ return nil }}\n        return Self({})\n    }}\n    var json: JSON {{ .object([{}]) }}\n}}\n",
                    decl.join("\n"), checks.join(", "), args.join(", "), values.join(", ")));
            } else {
                types.push_str(&format!("internal data class {name}(\n{}\n) {{\n    companion object {{\n        fun read(v: Json?): {name}? {{\n{}\n            return {name}({})\n        }}\n    }}\n    val json: Json get() = Json.Obj(mapOf({}))\n}}\n",
                    decl.join(",\n"), checks.join("\n"), args.join(", "), values.join(", ")));
            }
            Binding {
                ty: name.into(),
                read: format!("{name}.read({input})"),
                json: format!("{output}.json"),
                structured: true,
            }
        }
        _ => {
            let (ty, field, constructor) = match t {
                NativeType::Boolean => (if swift { "Bool" } else { "Boolean" }, "bool", "Bool"),
                NativeType::Number => ("Double", "number", "Num"),
                _ => ("String", "string", "Str"),
            };
            let json = if swift {
                format!("JSON.{field}({output})")
            } else {
                format!("Json.{constructor}({output})")
            };
            Binding {
                ty: ty.into(),
                read: format!("{input}?.{field}"),
                json,
                structured: false,
            }
        }
    }
}

fn swift(c: &NativeContract, types: &mut String, cases: &mut String, service: bool) {
    let name = &c.name;
    let mut fields = String::new();
    let mut args = Vec::new();
    let mut checks = Vec::new();
    for (key, t) in &c.props {
        let b = binding(
            t,
            &format!("Perk{name}_prop_{key}"),
            &format!("w.attrs[\"value-{key}\"]"),
            "",
            true,
            types,
        );
        fields.push_str(&format!("    let prop_{key}: {}\n", b.ty));
        checks.push(format!("let prop_{key} = {}", b.read));
        args.push(format!("prop_{key}: prop_{key}"));
    }
    for (key, t) in &c.events {
        let b = binding(
            t,
            &format!("Perk{name}_event_{key}"),
            "",
            "value",
            true,
            types,
        );
        fields.push_str(&format!(
            "    let on_{key}: @MainActor ({}) -> Void\n",
            b.ty
        ));
        if b.structured {
            args.push(format!("on_{key}: {{ value in if let payload = {}.encoded {{ emit(\"{key}\", payload) }} }}", b.json));
        } else {
            args.push(format!("on_{key}: {{ emit(\"{key}\", String($0)) }}"));
        }
    }
    types.push_str(&format!("struct Perk{name} {{\n{fields}}}\n"));
    cases.push_str(&format!("case \"{name}\":\n"));
    if service {
        let guard = if checks.is_empty() { String::new() } else {
            format!("guard {} else {{ return nil }}", checks.join(", "))
        };
        cases.push_str(&format!("    return {name}().bind(app, session) {{ w, emit in\n        {guard}\n        return Perk{name}({})\n    }}\n", args.join(", ")));
        return;
    }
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

fn kotlin(c: &NativeContract, types: &mut String, cases: &mut String, service: bool) {
    let name = &c.name;
    let mut fields = String::new();
    let mut args = Vec::new();
    let mut checks = Vec::new();
    cases.push_str(&format!("\"{name}\" -> {{\n"));
    if service {
        cases.push_str(&format!("            {name}().bind(app, session) {{ w, emit ->\n"));
    }
    for (key, t) in &c.props {
        let b = binding(
            t,
            &format!("Perk{name}_prop_{key}"),
            &format!("w.attrs[\"value-{key}\"]"),
            "",
            false,
            types,
        );
        fields.push_str(&format!("    val prop_{key}: {},\n", b.ty));
        cases.push_str(&format!("                val prop_{key} = {}\n", b.read));
        checks.push(format!("prop_{key} != null"));
        args.push(format!("prop_{key}"));
    }
    for (key, t) in &c.events {
        let b = binding(
            t,
            &format!("Perk{name}_event_{key}"),
            "",
            "value",
            false,
            types,
        );
        fields.push_str(&format!("    val on_{key}: ({}) -> Unit,\n", b.ty));
        if b.structured {
            args.push(format!("{{ value -> runCatching {{ {}.encoded() }}.getOrNull()?.let {{ emit(\"{key}\", it) }} }}", b.json));
        } else {
            let value = if *t == NativeType::String {
                "it"
            } else {
                "it.toString()"
            };
            args.push(format!("{{ emit(\"{key}\", {value}) }}"));
        }
    }
    types.push_str(&format!("internal class Perk{name}(\n{fields})\n"));
    if service {
        let value = format!("Perk{name}({})", args.join(", "));
        let body = if checks.is_empty() { value } else {
            format!("if ({}) {value} else null", checks.join(" && "))
        };
        cases.push_str(&format!("                {body}\n            }}\n        }}\n"));
        return;
    }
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
    fn support_survives_view_removal_until_unlisted() {
        let mut p = Project::sample("support-files", Mode::Run);
        p.crate_dir = p.dir.join("source");
        for (platform, ext) in [("ios", "swift"), ("android", "kt")] {
            let dir = p.crate_dir.join("native").join(platform);
            std::fs::create_dir_all(&dir).unwrap();
            for file in ["Helper", "Dial", "Other"] {
                std::fs::write(dir.join(format!("{file}.{ext}")), "// source").unwrap();
            }
        }
        p.config.native.ios_support = vec!["Helper.swift".into()];
        p.config.native.android_support = vec!["Helper.kt".into()];
        for views in [vec!["Dial", "Other"], vec!["Other"], vec![], vec![]] {
            let tree: Vec<_> = views
                .iter()
                .map(|name| json!({"widget":"NativeView","attrs":{"name":{"lit":name}}}))
                .collect();
            p.screens = json!({"screens":[{"document":{"tree":tree}}]}).to_string();
            let ios = ios::generate(&p, "https://example.test")
                .unwrap()
                .join("Perk/Sources/PerkUI");
            let android = android::generate(&p, "https://example.test", Path::new("/sdk"))
                .unwrap()
                .join("app/src/main/kotlin/dev/perk/ui");
            for (dir, ext) in [(ios, "swift"), (android, "kt")] {
                assert_eq!(
                    dir.join(format!("AppSupport_Helper.{ext}")).exists(),
                    !p.config.native.ios_support.is_empty()
                );
                assert_eq!(
                    dir.join(format!("AppView_Dial.{ext}")).exists(),
                    views.contains(&"Dial")
                );
                assert_eq!(
                    dir.join(format!("AppView_Other.{ext}")).exists(),
                    views.contains(&"Other")
                );
            }
            if views.is_empty() {
                p.config.native.ios_support.clear();
                p.config.native.android_support.clear();
            }
        }
        for bad in [
            "../Helper.swift",
            "Missing.swift",
            "Helper.kt",
            "Helper.swift",
        ] {
            p.config.native.ios_support = vec!["Helper.swift".into(), bad.into()];
            assert!(Extensions::prepare(&p, Target::Ios).is_err());
        }
        std::fs::remove_dir_all(&p.dir).unwrap();
    }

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
            ]}}]})
            .to_string();
            let ios = ios::generate(&p, "https://example.test").unwrap();
            let android = android::generate(&p, "https://example.test", Path::new("/sdk"))
                .unwrap()
                .join("app");
            let swift = ios.join("Perk/Sources/PerkUI");
            let kotlin = android.join("src/main/kotlin/dev/perk/ui");
            let text = |file| std::fs::read_to_string(file).unwrap();
            let settings = text(ios.join("Perk/Package.swift"));
            let deps = text(android.join("build.gradle.kts"));
            let manifest = text(android.join("src/main/AndroidManifest.xml"));
            let dispatch = text(kotlin.join("Widgets.kt"));
            assert_eq!(
                manifest.contains("androidx.core.content.FileProvider"),
                camera
            );
            assert_eq!(
                android.join("src/main/res/xml/perk_camera.xml").exists(),
                camera
            );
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
        assert!(swift.join("MapWidget.swift").is_file());
        assert!(kotlin.join("MapWidget.kt").is_file());
        assert!(text(&info).contains("NSFaceIDUsageDescription"));
        assert!(text(&manifest).contains("USE_BIOMETRIC"));
        assert!(text(&manifest).contains("PerkSessionService"));
        assert!(text(&manifest).contains("ReminderReceiver"));
        assert!(swift.join("CanvasWidget.swift").is_file());
        assert!(kotlin.join("CanvasWidget.kt").is_file());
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
        assert!(!swift.join("MapWidget.swift").exists());
        assert!(!kotlin.join("MapWidget.kt").exists());
        assert!(!text(&info).contains("NSFaceIDUsageDescription"));
        assert!(!text(&manifest).contains("PerkSessionService"));
        assert!(!text(&manifest).contains("ReminderReceiver"));
        assert!(!swift.join("AppView_Accuracy.swift").exists());
        assert!(!kotlin.join("AppView_Accuracy.kt").exists());
        assert!(!text(&info).contains("NSLocationWhenInUseUsageDescription"));
        assert!(!text(&manifest).contains("ACCESS_COARSE_LOCATION"));
        std::fs::remove_dir_all(p.dir).unwrap();
    }
}
