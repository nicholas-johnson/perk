//! Private to one Cargo OUT_DIR. Cache only the last successful set of outputs.
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Default)]
pub(crate) struct Inputs(Sha256);

impl Inputs {
    pub fn add(&mut self, bytes: impl AsRef<[u8]>) {
        let bytes = bytes.as_ref();
        self.0.update((bytes.len() as u64).to_le_bytes());
        self.0.update(bytes);
    }

    pub fn finish(self) -> String {
        format!("{:x}", self.0.finalize())
    }

    // File contents, rather than timestamps, allow unchanged editor saves.
    pub fn tree(&mut self, path: &Path) -> Result<(), String> {
        self.visit(path, &mut BTreeSet::new())
            .map_err(|e| format!("tracking {}: {e}", path.display()))
    }

    fn visit(&mut self, path: &Path, seen: &mut BTreeSet<PathBuf>) -> std::io::Result<()> {
        self.add(path.as_os_str().as_encoded_bytes());
        if !path.try_exists()? {
            self.add("missing");
        } else if path.is_dir() {
            self.add("dir");
            if seen.insert(path.canonicalize()?) {
                let mut children = fs::read_dir(path)?
                    .map(|e| e.map(|e| e.path()))
                    .collect::<Result<Vec<_>, _>>()?;
                children.sort();
                for child in children {
                    self.visit(&child, seen)?;
                }
            }
        } else {
            self.add("file");
            self.add(fs::read(path)?);
        }
        Ok(())
    }

    // Do not read an entire native tool binary on each rebuild.
    pub fn tool(&mut self, root: &Path, program: &Path) -> bool {
        let path = if program.components().count() > 1 {
            root.join(program)
        } else {
            let Some(path) = std::env::var_os("PATH").and_then(|paths| {
                std::env::split_paths(&paths)
                    .map(|dir| dir.join(program))
                    .find(|p| p.is_file())
            }) else {
                return false;
            };
            path
        };
        let Ok(real) = path.canonicalize() else {
            return false;
        };
        let Ok(stat) = real.metadata() else {
            return false;
        };
        let Ok(time) = stat.modified() else {
            return false;
        };
        println!("cargo:rerun-if-changed={}", path.display());
        self.add(real.as_os_str().as_encoded_bytes());
        self.add(stat.len().to_le_bytes());
        self.add(format!("{time:?}"));
        true
    }
}

type Records = BTreeMap<String, (String, String)>;

pub(crate) struct Cache {
    path: PathBuf,
    previous: Records,
    next: Records,
    pub common: Inputs,
}

impl Cache {
    pub fn open(cfg: &crate::Config, extra: &[PathBuf]) -> Result<Self, String> {
        let path = cfg.out_dir.join("perk-asset-cache-v1.json");
        let previous = fs::read(&path)
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default();
        let root = &cfg.crate_dir;
        let mut common = Inputs::default();
        common.add(root.as_os_str().as_encoded_bytes());
        common.add([cfg.dev as u8]);
        for name in [
            "package.json",
            "package-lock.json",
            "yarn.lock",
            "pnpm-lock.yaml",
            "bun.lock",
            "tsconfig.json",
            "jsconfig.json",
        ] {
            let input = root.join(name);
            if input.is_file() {
                println!("cargo:rerun-if-changed={}", input.display());
                common.tree(&input)?;
            }
        }
        for input in extra {
            common.tree(&root.join(input))?;
        }
        Ok(Self {
            path,
            previous,
            next: Records::new(),
            common,
        })
    }

    pub fn get(&mut self, name: &str, key: &str) -> Option<String> {
        let record = self.previous.get(name)?;
        if record.0 != key {
            return None;
        }
        self.next.insert(name.into(), record.clone());
        Some(record.1.clone())
    }

    pub fn put(&mut self, name: &str, key: String, body: &str) {
        self.next.insert(name.into(), (key, body.into()));
    }

    pub fn save(self) -> Result<(), String> {
        if self.next != self.previous {
            let bytes = serde_json::to_vec(&self.next).map_err(|e| e.to_string())?;
            let tmp = self.path.with_extension("tmp");
            fs::write(&tmp, bytes)
                .and_then(|_| fs::rename(tmp, &self.path))
                .map_err(|e| format!("writing {}: {e}", self.path.display()))?;
        }
        Ok(())
    }
}
