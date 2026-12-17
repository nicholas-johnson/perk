use sha2::{Digest, Sha256};
use std::fmt::Write;

pub fn registration(
    enabled: bool,
    assets: &mut Vec<(String, &str, String)>,
) -> Option<(String, usize, usize)> {
    if !enabled {
        return None;
    }
    let js = super::browser_source(include_str!("register-worker.js"), false);
    let name = format!("register.{}.js", super::hash(&js));
    let info = (
        format!(r#"<script defer data-perk-sw src="/_perk/assets/{name}"></script>"#),
        js.len(),
        super::browser::gzip_len(&js),
    );
    assets.push((name, "text/javascript; charset=utf-8", js));
    Some(info)
}

pub fn emit(
    cfg: &super::Config,
    assets: &[(String, &str, String)],
    pipeline: &super::assets::Pipeline,
    public: &mut String,
) -> Result<(), String> {
    let mut entries = assets
        .iter()
        .map(|(name, _, js)| (name, js.as_bytes()))
        .chain(
            pipeline
                .files
                .iter()
                .map(|(name, bytes)| (name, bytes.as_slice())),
        )
        .map(|(name, bytes)| format!(r#"["_perk/assets/{name}","{:x}"]"#, Sha256::digest(bytes)))
        .collect::<Vec<_>>();
    entries.sort();
    entries.dedup();
    let files = entries.join(",");
    let source = include_str!("worker.js");
    let version = Sha256::digest(format!("{source}{files}"));
    let worker = format!("const version = \"{version:x}\", files = [{files}];\n{source}");
    std::fs::write(cfg.out_dir.join("perk-sw.js"), &worker).map_err(|e| e.to_string())?;
    let _ = writeln!(
        public,
        r#"            ::perk::PublicFile {{ path: "/perk-sw.js", content_type: "text/javascript; charset=utf-8", body: include_bytes!(concat!(env!("OUT_DIR"), "/perk-sw.js")), etag: "{version:x}" }},"#
    );
    Ok(())
}
