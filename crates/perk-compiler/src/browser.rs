//! Per-build browser assets. All generated imports are direct, so a page
//! pays once for its entry point and once for each selected shared module.
use flate2::{Compression, write::GzEncoder};
use std::io::Write;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default)]
pub struct JsSizes {
    pub page: usize,
    pub runtime: usize,
    pub loading: usize,
    pub navigation: usize,
    pub lifecycle: usize,
    pub forms: usize,
    /// Sum of the separately compressed responses, excluding inline data.
    pub gzip: usize,
}

impl JsSizes {
    pub fn total(self) -> usize {
        self.page + self.runtime + self.loading + self.navigation + self.lifecycle + self.forms
    }
}

pub(crate) fn gzip_len(body: &str) -> usize {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(body.as_bytes()).unwrap();
    encoder.finish().unwrap().len()
}

struct Module {
    placeholder: &'static str,
    name: String,
    body: String,
    gzip: usize,
    used: bool,
}

impl Module {
    fn new(placeholder: &'static str, stem: &str, body: String) -> Self {
        let name = format!("{stem}.{}.js", super::hash(&body));
        Self {
            placeholder,
            name,
            gzip: gzip_len(&body),
            body,
            used: false,
        }
    }
}

pub(crate) struct Browser {
    runtime: Module,
    keyed: Module,
    modules: [Module; 7],
}

impl Browser {
    pub fn new(dev: bool) -> Self {
        let runtime = Module::new("__RUNTIME__", "runtime", super::browser_variant(super::RUNTIME_JS, dev, false));
        let keyed = Module::new("__RUNTIME__", "runtime", super::runtime_js(dev));
        let modules = [
            Module::new("__LOADING__", "loading", super::browser_source(include_str!("loading.js"), dev)),
            Module::new(
                "__NAVIGATION__",
                "navigation",
                super::browser_source(include_str!("navigation.js"), dev),
            ),
            Module::new("__HISTORY__", "history", super::browser_source(include_str!("navigation-history.js"), dev)),
            Module::new("__LAYOUT__", "layout", super::browser_source(include_str!("layout-lifecycle.js"), dev)),
            Module::new("__LIFECYCLE__", "lifecycle", super::browser_source(include_str!("lifecycle.js"), dev)),
            Module::new("__MODULES__", "modules", super::browser_source(include_str!("module-lifecycle.js"), dev)),
            Module::new("__FORMS__", "forms", super::browser_source(include_str!("forms.js"), dev)),
        ];
        Self { runtime, keyed, modules }
    }

    pub fn link(
        &mut self,
        js: &str,
        project: Option<&Path>,
        outputs: &std::collections::BTreeMap<String, String>,
    ) -> (String, JsSizes) {
        let mut sizes = JsSizes::default();
        let mut history = 0;
        let mut layout = 0;
        let mut modules = 0;
        let mut imports = Vec::new();
        let mut linked = js.to_owned();
        // Only the generated import prelude is eligible for substitution.
        let prelude = js
            .lines()
            .take_while(|line| line.starts_with("import { "))
            .collect::<Vec<_>>();
        // Keep the row index out of routes without a keyed state loop.
        let runtime = if js.contains("keyed: [") { &mut self.keyed } else { &mut self.runtime };
        let modules_iter = std::iter::once(runtime).chain(&mut self.modules);
        for (module, bytes) in modules_iter.zip([
            &mut sizes.runtime,
            &mut sizes.loading,
            &mut sizes.navigation,
            &mut history,
            &mut layout,
            &mut sizes.lifecycle,
            &mut modules,
            &mut sizes.forms,
        ]) {
            let marker = format!("\"./{}\"", module.placeholder);
            if prelude
                .iter()
                .any(|line| line.ends_with(&format!("{marker};")))
            {
                linked = linked.replacen(&marker, &format!("\"./{}\"", module.name), 1);
                module.used = true;
                imports.push(module.name.as_str());
                *bytes = module.body.len();
                sizes.gzip += module.gzip;
            }
        }
        sizes.navigation += history + layout;
        sizes.lifecycle += modules;
        // A page can also import a bare package. Its second bundling pass
        // must leave our already emitted sibling files in place.
        imports.extend(outputs.values().filter_map(|path| path.strip_prefix("assets/"))
            .filter(|file| file.ends_with(".js") && linked.contains(*file)));
        let entry = match project {
            Some(dir) => super::bundle_browser(&linked, &imports, dir),
            None => linked,
        };
        sizes.page = entry.len();
        sizes.gzip += gzip_len(&entry);
        (entry, sizes)
    }

    pub fn assets(self) -> impl Iterator<Item = (String, &'static str, String)> {
        [self.runtime, self.keyed]
            .into_iter()
            .chain(self.modules)
            .filter(|m| m.used)
            .map(|m| (m.name, "text/javascript; charset=utf-8", m.body))
    }
}
