use super::*;
use crate::resolvers::Resolvers;

fn fixture(src: &str) -> (PathBuf, PathBuf, Buffers) {
    let root = std::env::temp_dir().join(format!("perk-editor-{}", std::process::id()));
    let path = root.join("src/routes/posts/[slug].perk");
    let files = Buffers::from([
        (path.clone(), src.into()),
        (root.join("src/lib/Card.perk"), "<h2>{title}</h2>".into()),
        (root.join("src/routes/broken.perk"), "<p>".into()),
    ]);
    (root, path, files)
}

#[test]
fn prop_diagnostic_points_to_the_original_attribute() {
    let src =
        "<script>import Card from '$lib/Card.perk';</script>\n<Card title='a' tittle='typo' />";
    let (root, path, mut files) = fixture(src);
    files.insert(
        root.join("src/routes/layout.perk"),
        "<main><slot /></main>".into(),
    );
    let issues = diagnostics(&root, &path, &files);
    let wrong = issues
        .iter()
        .find(|i| i.message.contains("tittle"))
        .unwrap();
    assert_eq!(wrong.file, path);
    assert_eq!(&src[wrong.start..wrong.end], "tittle");
    assert_eq!(wrong.line, 2);
    let prop = definition(&root, &path, &files, src.find("title=").unwrap()).unwrap();
    assert_eq!(prop.file, root.join("src/lib/Card.perk"));
    assert_eq!(prop.start, 5);
    assert!(
        complete(&root, &path, &files, src.find("tittle").unwrap())
            .iter()
            .any(|i| i.label == "title")
    );
    files.insert(prop.file, "<p>{title} {tittle}</p>".into());
    assert!(diagnostics(&root, &path, &files).is_empty());
}

#[test]
fn shadowed_names_and_broken_siblings() {
    let src = "<script>let n=$state(0); function local(n){return n+1}</script><p>{n} {slug}</p>";
    let (root, path, files) = fixture(src);
    let at = src.find("n+1").unwrap();
    let local = definition(&root, &path, &files, at).unwrap();
    assert_eq!(local.start, src.find("n){").unwrap());
    let top = definition(&root, &path, &files, src.find("{n}").unwrap() + 1).unwrap();
    assert_eq!(top.start, src.find("n=").unwrap());
    assert!(
        complete(&root, &path, &files, at)
            .iter()
            .any(|c| c.label == "slug")
    );
    let broken = root.join("src/routes/broken.perk");
    assert!(!diagnostics(&root, &broken, &files).is_empty());
}

#[test]
fn fields_are_limited_to_the_browser_projection() {
    let src = r#"<script>import { account } from "$sources"; let show = $state(false);</script>
<DataSource source={account} load="server" let:data>
<p>{data.secret}</p>{#if show}<p>{data.name}</p>{/if}<p>{data.}</p>
</DataSource>"#;
    let (root, path, files) = fixture(src);
    let items = complete(&root, &path, &files, src.find("data.}").unwrap() + 5);
    assert_eq!(
        items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
        ["name"]
    );
}

#[test]
fn keyboard_labels_and_image_checks() {
    let src = r#"<input id="a"><label for="a">A</label><label>B<input /></label><img alt="" src="/logo"><input type="hidden"><input hidden><img src="/pic"><div onclick={() => 1}>x</div><textarea></textarea>"#;
    let issues = warnings(Path::new("page.perk"), src);
    assert_eq!(issues.len(), 3, "{issues:?}");
    assert!(issues.iter().all(|d| d.severity == "warning"));
    let phone = r#"<Screen title="Test"><TextField value=""/><TextField value="" label="Name"/><Image src="/pic"/></Screen>"#;
    assert_eq!(warnings(Path::new("page.native.perk"), phone).len(), 2);
}

#[test]
fn inference_preserves_privacy_and_browser_bytes() {
    let src = r#"<script>import { feed } from "$sources";</script>
<DataSource source={feed} load="client" let:data>
{#each data.items as row}<p>{row.displayName} {row.count} {row.enabled} {row.other}</p>{/each}
</DataSource>"#;
    let types = Resolvers::parse(
        "sources.rs".into(),
        r#"
struct Item {display_name: Option<String>,count:u32,enabled:bool,other:Custom,secret:String}
struct Feed {items: Vec<Item>}
pub async fn feed(_: &Ctx)->Result<Feed,Error>{todo!()}
"#,
    );
    let page = crate::parse::parse(src).unwrap();
    let options = crate::Options {
        state_type: "State",
        sources_module: "sources",
    };
    let before = codegen::generate(&page, &options).unwrap();
    let after = codegen::generate_typed(&page, &options, &[], None, &types).unwrap();
    assert_eq!(before.js, after.js);
    assert_eq!(before.rust, after.rust);
    let ts = after.declaration;
    for part in [
        "Array<",
        r#""displayName"?: string | null"#,
        r#""count"?: number"#,
        r#""enabled"?: boolean"#,
        r#""other"?: unknown"#,
    ] {
        assert!(ts.contains(part), "{ts}");
    }
    assert!(!ts.contains("secret"));
}

#[test]
fn component_paths_and_handler_parameters_resolve_in_the_right_client() {
    let text = r#"<script>import Card from "$lib/Card.perk"; let item = $state(1);</script>
<button onclick={(item) => console.log(item)}>Press</button>"#;
    let (root, path, mut files) = fixture(text);
    files.insert(
        root.join("src/lib/Other.native.perk"),
        "<Text>Other</Text>".into(),
    );
    let paths = complete(&root, &path, &files, text.find("Card.perk").unwrap());
    assert_eq!(
        paths.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
        ["Card.perk"]
    );
    let import = definition(&root, &path, &files, text.find("Card.perk").unwrap() + 2).unwrap();
    assert_eq!(import.file, root.join("src/lib/Card.perk"));
    let handler = definition(&root, &path, &files, text.rfind("item").unwrap()).unwrap();
    assert_eq!(handler.start, text.find("(item)").unwrap() + 1);
}

#[test]
fn typing_incomplete_files_is_safe_at_character_boundaries() {
    let text = r#"<script lang="ts">let price: number = $state(1);</script>
<p>🍐 {price}</p><input type="number" bind:value={price} />"#;
    let (root, path, mut files) = fixture(text);
    for (at, _) in text.char_indices() {
        files.insert(path.clone(), text[..at].to_owned());
        for d in diagnostics(&root, &path, &files) {
            assert!(
                d.start <= d.end
                    && d.end <= at
                    && text.is_char_boundary(d.start)
                    && text.is_char_boundary(d.end)
            );
        }
        complete(&root, &path, &files, at);
    }
}

#[test]
fn nested_component_diagnostics_follow_unsaved_imports() {
    let (root, _, mut files) = fixture("");
    let parent = root.join("src/lib/Panel.perk");
    let text = r#"<script>import Card from "./Card.perk";</script><Card title="Ok" clone="No"/>"#;
    files.insert(parent.clone(), text.to_owned());
    let issues = diagnostics(&root, &parent, &files);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].file, parent);
    assert_eq!(&text[issues[0].start..issues[0].end], "clone");
}
