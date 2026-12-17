//! Imported files are compiled before components expand. Only generated
//! URLs reach the template. No decoder or asset selector runs in a request.
use crate::{
    Diag,
    expr::Expr,
    parse::{Attr, AttrValue, Element, Node, PageFile, Part, ScopeMark},
};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use oxc_ast::ast::{ImportDeclarationSpecifier, Statement};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Cursor,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(crate) struct Pipeline {
    pub inputs: BTreeSet<PathBuf>,
    pub files: BTreeMap<String, Vec<u8>>,
    pictures: BTreeMap<(String, Vec<u32>), Picture>,
    checking: bool,
}

#[derive(Clone)]
struct Picture {
    width: u32,
    height: u32,
    sources: [String; 3],
}

struct Asset {
    url: String,
    picture: Option<Picture>,
    pos: usize,
    used: bool,
}

fn widths(query: &str) -> Result<Vec<u32>, String> {
    if query == "responsive" {
        return Ok(vec![320, 640, 960, 1280, 1920]);
    }
    let Some(list) = query.strip_prefix("widths=") else {
        return Err("use ?responsive or ?widths=320,640 for an image import".into());
    };
    let mut result = Vec::new();
    for value in list.split(',') {
        let width = value.parse::<u32>().unwrap_or_default();
        if !(1..=8192).contains(&width) || result.len() == 12 {
            return Err("supply up to 12 integer widths from 1 to 8192".into());
        }
        result.push(width);
    }
    result.sort_unstable();
    result.dedup();
    Ok(result)
}

impl Pipeline {
    pub fn new(checking: bool) -> Self {
        Self {
            checking,
            ..Self::default()
        }
    }

    fn insert(&mut self, bytes: Vec<u8>, ext: &str) -> String {
        let name = format!("file.{:x}.{ext}", Sha256::digest(&bytes));
        let url = format!("/_perk/assets/{name}");
        self.files.entry(name).or_insert(bytes);
        url
    }

    fn picture(&mut self, url: &str, requested: Vec<u32>) -> Result<Picture, String> {
        let key = (url.to_owned(), requested);
        if let Some(pic) = self.pictures.get(&key) {
            return Ok(pic.clone());
        }
        let bytes = &self.files[url.trim_start_matches("/_perk/assets/")];
        let mut reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        if !matches!(
            reader.format(),
            Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
        ) || reader.format() != ImageFormat::from_path(url).ok()
        {
            return Err("responsive imports require a PNG, JPEG or WebP image with a matching file extension".into());
        }
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
        let (w, h) = decoder.dimensions();
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 32_000_000 {
            return Err("expected a nonempty image of at most 32 megapixels".into());
        }
        let orientation = decoder.orientation().map_err(|e| e.to_string())?;
        let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
        image.apply_orientation(orientation);
        let width = image.width();
        let height = image.height();
        let mut sets: [Vec<String>; 3] = Default::default();
        for size in key
            .1
            .iter()
            .map(|w| (*w).min(width))
            .collect::<BTreeSet<_>>()
        {
            let target_h = ((height as f64 * size as f64 / width as f64).round() as u32).max(1);
            let resized = image.resize_exact(size, target_h, image::imageops::FilterType::Lanczos3);
            for (set, ext) in sets.iter_mut().zip(["avif", "webp", "png"]) {
                let body = encode(&resized, ext).map_err(|e| e.to_string())?;
                set.push(format!("{} {size}w", self.insert(body, ext)));
            }
        }
        let pic = Picture {
            width,
            height,
            sources: sets.map(|set| set.join(", ")),
        };
        self.pictures.insert(key, pic.clone());
        Ok(pic)
    }

    fn resolve(
        &mut self,
        routes: &Path,
        file: &Path,
        spec: &str,
        ext: &str,
        pos: usize,
    ) -> Result<Asset, String> {
        let (name, query) = spec
            .split_once('?')
            .map_or((spec, None), |(p, q)| (p, Some(q)));
        let sizes = query.map(widths).transpose()?;
        let src = routes.parent().ok_or("missing source directory")?;
        let path = if let Some(rest) = name.strip_prefix("$lib/") {
            src.join("lib").join(rest)
        } else {
            file.parent().ok_or("invalid asset path")?.join(name)
        };
        let target = path
            .canonicalize()
            .map_err(|e| format!("cannot read asset `{name}`: {e}"))?;
        if !target.starts_with(src.canonicalize().map_err(|e| e.to_string())?) || !target.is_file()
        {
            return Err("import a file inside the application's source directory".into());
        }
        self.inputs.insert(path);
        self.inputs.insert(target.clone());
        let bytes = std::fs::read(&target).map_err(|e| e.to_string())?;
        let url = self.insert(bytes, ext);
        let picture = if self.checking {
            None
        } else {
            sizes.map(|s| self.picture(&url, s)).transpose()?
        };
        Ok(Asset {
            url,
            picture,
            pos,
            used: false,
        })
    }

    pub fn lower(&mut self, routes: &Path, file: &Path, page: &mut PageFile) -> Result<(), Diag> {
        let Some((script, base)) = &mut page.script else {
            return Ok(());
        };
        if !script.contains("import") {
            return Ok(());
        }
        let arena = oxc_allocator::Allocator::default();
        let mut assets = BTreeMap::new();
        let mut bytes = script.as_bytes().to_vec();
        {
            let parsed =
                oxc_parser::Parser::new(&arena, script, oxc_span::SourceType::mjs()).parse();
            for stmt in &parsed.program.body {
                let Statement::ImportDeclaration(decl) = stmt else {
                    continue;
                };
                let spec = decl.source.value.as_str();
                if !["./", "../", "$lib/"].iter().any(|p| spec.starts_with(p)) {
                    continue;
                }
                let name = spec.split('?').next().unwrap();
                let Some(ext) = Path::new(name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase)
                else {
                    continue;
                };
                if !matches!(
                    ext.as_str(),
                    "png"
                        | "jpg"
                        | "jpeg"
                        | "webp"
                        | "avif"
                        | "svg"
                        | "gif"
                        | "ico"
                        | "woff"
                        | "woff2"
                        | "ttf"
                        | "otf"
                        | "mp4"
                        | "webm"
                        | "mp3"
                        | "pdf"
                        | "wasm"
                        | "txt"
                ) {
                    continue;
                }
                let pos = *base + decl.span.start as usize;
                if crate::native::is_native_file(file) {
                    return Err(Diag::new(pos, "asset imports belong to web views"));
                }
                let Some([ImportDeclarationSpecifier::ImportDefaultSpecifier(item)]) =
                    decl.specifiers.as_deref().map(|items| items.as_slice())
                else {
                    return Err(Diag::new(pos, "use one default import for each asset"));
                };
                let binding = item.local.name.to_string();
                let asset = self
                    .resolve(routes, file, spec, &ext, pos)
                    .map_err(|e| Diag::new(pos, e))?;
                if assets.insert(binding, asset).is_some() {
                    return Err(Diag::new(pos, "duplicate asset name"));
                }
                for b in &mut bytes[decl.span.start as usize..decl.span.end as usize] {
                    if !matches!(*b, b'\r' | b'\n') {
                        *b = b' '
                    }
                }
            }
        }
        if assets.is_empty() {
            return Ok(());
        }
        *script = String::from_utf8(bytes).unwrap();
        for reference in crate::javascript::references(script, None) {
            if assets.contains_key(&reference.name) {
                return Err(Diag::new(
                    *base + reference.start,
                    "use imported assets directly in a template URL attribute",
                ));
            }
        }
        lower_nodes(&mut page.nodes, &mut assets)?;
        if let Some((name, a)) = assets.iter().find(|(_, a)| !a.used) {
            return Err(
                Diag::new(a.pos, format!("use `{name}` in src, href or poster"))
                    .help(format!("write src={{{name}}}")),
            );
        }
        Ok(())
    }
}

fn encode(image: &DynamicImage, ext: &str) -> image::ImageResult<Vec<u8>> {
    let mut bytes = Vec::new();
    match ext {
        "avif" => image.write_with_encoder(
            image::codecs::avif::AvifEncoder::new_with_speed_quality(&mut bytes, 8, 72),
        )?,
        "webp" => image.write_to(&mut Cursor::new(&mut bytes), ImageFormat::WebP)?,
        _ => image.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)?,
    }
    Ok(bytes)
}

fn attr(pos: usize, name: &str, value: String) -> Attr {
    Attr {
        pos,
        name: name.into(),
        value: AttrValue::Static(value),
    }
}

fn lower_nodes(nodes: &mut [Node], assets: &mut BTreeMap<String, Asset>) -> Result<(), Diag> {
    for node in nodes {
        match node {
            Node::Element(e) => {
                lower_nodes(&mut e.children, assets)?;
                let mut picture = None;
                for a in &mut e.attrs {
                    if let AttrValue::Handler { js, pos } = &a.value
                        && crate::javascript::references(js, None)
                            .iter()
                            .any(|r| assets.contains_key(&r.name))
                    {
                        return Err(Diag::new(
                            *pos,
                            "use imported assets directly in a template URL attribute",
                        ));
                    }
                    let AttrValue::Parts(parts) = &a.value else {
                        continue;
                    };
                    let [Part::Expr(Expr::Path { root, segs, .. })] = parts.as_slice() else {
                        continue;
                    };
                    let Some(asset) = assets.get_mut(root) else {
                        continue;
                    };
                    if !matches!(a.name.as_str(), "href" | "src" | "poster") || !segs.is_empty() {
                        return Err(Diag::new(
                            a.pos,
                            "asset references need a src, href or poster attribute",
                        ));
                    }
                    if asset.picture.is_some() && !(e.tag == "img" && a.name == "src") {
                        return Err(Diag::new(a.pos, "responsive assets need an img src"));
                    }
                    asset.used = true;
                    a.value = AttrValue::Static(asset.url.clone());
                    if asset.picture.is_some() {
                        picture = asset.picture.clone()
                    }
                }
                if let Some(pic) = picture {
                    let pos = e.pos;
                    if e.attrs
                        .iter()
                        .any(|a| matches!(a.name.as_str(), "width" | "height" | "srcset"))
                    {
                        return Err(Diag::new(
                            pos,
                            "the responsive import supplies width, height and srcset",
                        ));
                    }
                    let sizes = e.attrs.iter().find(|a| a.name == "sizes").cloned();
                    let [avif, webp, png] = pic.sources;
                    e.attrs.extend([
                        attr(pos, "width", pic.width.to_string()),
                        attr(pos, "height", pic.height.to_string()),
                        attr(pos, "srcset", png),
                    ]);
                    let mut children = vec![];
                    for (mime, set) in [("image/avif", avif), ("image/webp", webp)] {
                        let mut attrs =
                            vec![attr(pos, "type", mime.into()), attr(pos, "srcset", set)];
                        attrs.extend(sizes.clone());
                        children.push(Node::Element(Element {
                            id: 0,
                            tag: "source".into(),
                            attrs,
                            children: vec![],
                            void: true,
                            scope: ScopeMark::Open,
                            pos,
                        }));
                    }
                    let wrapper = Element {
                        id: 0,
                        tag: "picture".into(),
                        attrs: vec![],
                        children: vec![],
                        void: false,
                        scope: ScopeMark::Open,
                        pos,
                    };
                    children.push(Node::Element(std::mem::replace(e, wrapper)));
                    e.children = children;
                }
            }
            Node::Source {
                body,
                views,
                bind,
                pos,
                ..
            } => {
                if assets.contains_key(bind) {
                    return Err(Diag::new(*pos, "a data binding shadows an imported asset"));
                }
                lower_nodes(body, assets)?;
                for extra in [views.pending.as_mut(), views.failure.as_mut()]
                    .into_iter()
                    .flatten()
                {
                    lower_nodes(extra, assets)?
                }
            }
            Node::Each {
                body,
                item,
                index,
                pos,
                ..
            } => {
                if assets.contains_key(item)
                    || index.as_ref().is_some_and(|i| assets.contains_key(i))
                {
                    return Err(Diag::new(*pos, "a row name shadows an imported asset"));
                }
                lower_nodes(body, assets)?;
            }
            Node::Use { children, .. } => lower_nodes(children, assets)?,
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    lower_nodes(body, assets)?
                }
                if let Some(body) = els {
                    lower_nodes(body, assets)?
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn responsive_assets_are_shared_and_content_addressed() {
        let dir = std::env::temp_dir().join(format!("perk-assets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let routes = dir.join("src/routes");
        let lib = dir.join("src/lib");
        for path in [&routes, &lib, &dir.join("public")] {
            fs::create_dir_all(path).unwrap();
        }
        fs::write(dir.join("public/plain.txt"), "plain").unwrap();
        fs::write(lib.join("guide.pdf"), "pdf data").unwrap();
        fs::write(
            routes.join("index.perk"),
            r#"<script>
            import cover from "$lib/cover.png?widths=4,8,16";
            import guide from "$lib/guide.pdf";
            </script>
            <img src={cover} alt="Cover" sizes="50vw">
            <a href={guide}>Read</a>"#,
        )
        .unwrap();
        fs::write(
            routes.join("about.perk"),
            r#"<script>import Photo from "$lib/Photo.perk";</script><Photo />"#,
        )
        .unwrap();
        fs::write(
            lib.join("Photo.perk"),
            r#"<script>import photo from "./copy.png?widths=8,4";</script>
            <img src={photo} alt="Photo">"#,
        )
        .unwrap();
        let build = |color| {
            for file in ["cover.png", "copy.png"] {
                image::RgbaImage::from_pixel(8, 4, image::Rgba([color, 20, 220, 255]))
                    .save(lib.join(file))
                    .unwrap();
            }
            let cfg = crate::Config {
                routes_dir: routes.clone(),
                out_dir: dir.join("out"),
                crate_dir: dir.clone(),
                state_type: "crate::AppState".into(),
                sources_module: "crate::sources".into(),
                dev: false,
                tailwind: None,
                css_scope: true,
                static_output: true,
                render_markdown: None,
            };
            let _ = fs::remove_dir_all(&cfg.out_dir);
            let pages = crate::compile_quiet(&cfg).unwrap();
            assert_eq!(pages.len(), 2);
            assert!(pages.iter().all(|p| p.js_bytes == 0));
            let rust = fs::read_to_string(cfg.out_dir.join("perk_generated.rs")).unwrap();
            for text in [
                "picture",
                "srcset",
                "image/avif",
                "image/webp",
                "image/png",
                " 4w",
                " 8w",
                "/plain.txt",
            ] {
                assert!(rust.contains(text), "{text}");
            }
            assert!(!rust.contains(" 16w"));
            let mut names = BTreeSet::new();
            for entry in fs::read_dir(cfg.out_dir.join("perk_assets"))
                .unwrap()
                .flatten()
            {
                let name = entry.file_name().into_string().unwrap();
                if !name.starts_with("file.") {
                    continue;
                }
                let bytes = fs::read(entry.path()).unwrap();
                let ext = name.rsplit('.').next().unwrap();
                assert_eq!(name, format!("file.{:x}.{ext}", Sha256::digest(&bytes)));
                if ext == "avif" {
                    assert_eq!(&bytes[4..12], b"ftypavif");
                } else if ext != "pdf" {
                    let img = image::load_from_memory(&bytes).unwrap();
                    assert!(matches!((img.width(), img.height()), (8, 4) | (4, 2)));
                }
                if matches!(ext, "avif" | "webp") {
                    assert!(rust.matches(&name).count() >= 3);
                }
                names.insert(name);
            }
            for ext in [".avif", ".webp"] {
                assert_eq!(names.iter().filter(|n| n.ends_with(ext)).count(), 2);
            }
            names
        };
        let first = build(100);
        assert_eq!(first, build(100));
        let changed = build(250);
        let common = first.intersection(&changed).collect::<Vec<_>>();
        assert_eq!(common.len(), 1);
        assert!(common[0].ends_with(".pdf"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_imports_have_source_diagnostics() {
        assert!(widths("widths=0").is_err());
        assert!(widths("widths=8193").is_err());
        assert!(widths("widths=320,").is_err());
        assert_eq!(widths("widths=800,320,320").unwrap(), [320, 800]);
        let dir = std::env::temp_dir().join(format!("perk-invalid-asset-{}", std::process::id()));
        let routes = dir.join("src/routes");
        fs::create_dir_all(&routes).unwrap();
        fs::write(dir.join("private.txt"), "private").unwrap();
        fs::write(routes.join("broken.png"), "text").unwrap();
        for (spec, msg) in [
            ("../../private.txt", "inside"),
            ("./broken.png?responsive", "PNG"),
            ("./broken.png?widths=0", "integer widths"),
            ("./missing.png", "cannot read"),
        ] {
            let src =
                format!(r#"<script>import file from "{spec}";</script><img src={{file}} alt="">"#);
            let mut page = crate::parse::parse(&src).unwrap();
            let err = Pipeline::default()
                .lower(&routes, &routes.join("index.perk"), &mut page)
                .unwrap_err()
                .render("index.perk", &src);
            assert!(err.contains(msg), "{err}");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
