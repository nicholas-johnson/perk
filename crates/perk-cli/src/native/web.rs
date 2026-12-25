//! Include the browser runtime only for screens which use it. Local documents
//! are self-contained assets, so no directory (or adjacent secrets) is copied.
use super::{Project, write};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Default)]
pub(super) struct Web {
    pub enabled: bool,
    pub camera: bool,
    pub transfers: bool,
    pub maps: bool,
    pub biometric: bool,
    pub reminders: bool,
    pub tracking: bool,
    pub audio: bool,
    pub location: bool,
    pub downloads: bool,
    pub store: bool,
    pub photo: bool,
    pub playback: bool,
    assets: BTreeSet<String>,
}

impl Web {
    pub fn prepare(project: &Project, output: &Path) -> Result<Self, String> {
        let mut web = Self::default();
        let screens: Value = serde_json::from_str(&project.screens)
            .map_err(|e| format!("reading screens.json: {e}"))?;
        for screen in screens["screens"].as_array().into_iter().flatten() {
            web.visit(&screen["document"]["tree"])?;
            web.visit(&screen["document"]["functions"])?;
        }
        web.visit(&screens["not_found"]["tree"])?;
        web.visit(&screens["not_found"]["functions"])?;
        if output.exists() {
            std::fs::remove_dir_all(output)
                .map_err(|e| format!("clearing {}: {e}", output.display()))?;
        }
        for name in &web.assets {
            let mut path = project.crate_dir.join("web");
            for segment in name.split('/') {
                if path.is_symlink() {
                    return Err(format!(
                        "WebView assets cannot use symlinks: {}",
                        path.display()
                    ));
                }
                path.push(segment);
            }
            if path.is_symlink() || !path.is_file() {
                return Err(format!(
                    "expected a regular WebView document at {}",
                    path.display()
                ));
            }
            let html = std::fs::read_to_string(&path)
                .map_err(|e| format!("reading {}: {e}", path.display()))?;
            write(&output.join(name), html.as_bytes())?;
        }
        Ok(web)
    }

    pub fn local(&self) -> bool {
        !self.assets.is_empty()
    }

    fn visit(&mut self, node: &Value) -> Result<(), String> {
        match node {
            Value::Object(map) => {
                match node["effect"].as_str() {
                    Some("location") => self.location = true,
                    Some("biometric") => self.biometric = true,
                    Some("startLocation") => {
                        self.tracking = true;
                        self.location = true;
                    }
                    Some("playAudio") => self.audio = true,
                    Some("notify" | "cancelNotification") => self.reminders = true,
                    _ => {}
                }
                if map.contains_key("attrs") {
                    if matches!(
                        node["widget"].as_str(),
                        Some("Camera" | "PhotoPicker" | "FilePicker")
                    ) && node["attrs"].get("collection").is_some()
                    {
                        self.transfers = true;
                    }
                    match node["widget"].as_str() {
                        Some("Map") => self.maps = true,
                        Some("Camera") => {
                            self.camera = true;
                            self.photo = true;
                        }
                        Some("Download") => self.downloads = true,
                        Some("Purchase" | "RestorePurchases") => self.store = true,
                        Some("PhotoPicker") => self.photo = true,
                        Some("Video" | "Audio") => self.playback = true,
                        _ => {}
                    }
                }
                if node["widget"] == "WebView" && map.contains_key("attrs") {
                    self.enabled = true;
                    if node["attrs"]["policy"]["lit"] == "local" {
                        let name = node["attrs"]["asset"]["lit"].as_str().unwrap_or_default();
                        if !name.ends_with(".html")
                            || name.split('/').any(|part| {
                                part.is_empty() || part.starts_with('.') || part.contains('\\')
                            })
                        {
                            return Err(format!("invalid WebView asset {name:?}"));
                        }
                        self.assets.insert(name.to_owned());
                    }
                }
                for child in map.values() {
                    self.visit(child)?;
                }
            }
            Value::Array(nodes) => {
                for child in nodes {
                    self.visit(child)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Omit optional template lines from generated projects.
pub(super) fn optional(template: &str, enabled: bool, marker: &str) -> String {
    template
        .split_inclusive('\n')
        .filter(|line| enabled || !line.contains(marker))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::Mode;

    #[test]
    fn bundle_only_declared_documents_and_remove_stale_assets() {
        let mut p = Project::sample("web", Mode::Run);
        p.crate_dir = p.dir.join("source");
        let output = p.dir.join("output/web");
        write(&p.crate_dir.join("web/sub/page.html"), b"page").unwrap();
        write(&p.crate_dir.join("web/hidden.html"), b"private").unwrap();
        p.screens = r#"{"screens":[{"document":{"tree":[{"children":[{"widget":"WebView","attrs":{"policy":{"lit":"local"},"asset":{"lit":"sub/page.html"}}}]}]}}]}"#.into();
        assert!(Web::prepare(&p, &output).unwrap().local());
        assert_eq!(
            std::fs::read(output.join("sub/page.html")).unwrap(),
            b"page"
        );
        assert!(!output.join("hidden.html").exists());
        p.screens = p.screens.replace("sub/page.html", "../hidden.html");
        assert!(Web::prepare(&p, &output).is_err());
        p.screens = r#"{"screens":[]}"#.into();
        assert!(!Web::prepare(&p, &output).unwrap().enabled);
        assert!(!output.exists());
        std::fs::remove_dir_all(p.dir).unwrap();
    }
}
