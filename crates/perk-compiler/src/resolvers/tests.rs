use super::*;

fn project(files: &[(&str, &str)]) -> (PathBuf, Buffers) {
    let root = std::env::temp_dir().join(format!("resolver-index-{}", std::process::id()));
    let buffers = files
        .iter()
        .map(|(path, src)| (root.join("src").join(path), src.to_string()))
        .collect();
    (root, buffers)
}

#[test]
fn reexports_aliases_and_nested_modules_preserve_projection() {
    let page = r#"<script>import { feed } from "$sources";</script>
        <DataSource source={feed} load="client" let:data>
          {#each data.items as row}<p>{row.displayName} {row.code} {row.tag}</p>{/each}
        </DataSource>"#;
    let (root, buffers) = project(&[
        ("routes/index.perk", page),
        ("lib.rs", "pub mod sources; mod models;"),
        (
            "models/mod.rs",
            "mod content; pub use self::content::{Row as Entry, Code};",
        ),
        (
            "models/content.rs",
            r#"
            type Label = std::string::String;
            pub type Code = u32;
            pub struct Row { pub display_name: Option<Label>, pub code: Code,
                #[serde(serialize_with = "encode")] pub tag: String, pub secret: bool }
        "#,
        ),
        (
            "sources.rs",
            r#"
            mod api;
            pub use self::api::load_all as feed;
            struct Row { display_name: bool }
            type Items = Vec<crate::models::Entry>;
        "#,
        ),
        (
            "sources/api.rs",
            r#"
            use super::Items as Rows;
            type Reply<T> = std::result::Result<T, Error>;
            pub struct Feed { pub items: Rows }
            pub async fn load_all() -> Reply<Feed> { todo!() }
        "#,
        ),
    ]);
    let types = Resolvers::with_buffers(&root, &buffers);
    assert_eq!(types.inputs.len(), 5);
    let resolver = &types.functions["feed"];
    assert_eq!(resolver.path, root.join("src/sources/api.rs"));
    assert_eq!(
        &buffers[&resolver.path][resolver.offset..resolver.end],
        "load_all"
    );
    let row = types.field(&resolver.ty, "items").unwrap();
    let display = types.field(&row.ty, "displayName").unwrap();
    assert_eq!(display.path, root.join("src/models/content.rs"));
    assert_eq!(
        &buffers[&display.path][display.offset..display.end],
        "display_name"
    );
    let ast = crate::parse::parse(page).unwrap();
    let opts = crate::Options {
        state_type: "State",
        sources_module: "sources",
    };
    let plain = crate::codegen::generate(&ast, &opts).unwrap();
    let inferred = crate::codegen::generate_typed(&ast, &opts, &[], None, &types).unwrap();
    assert_eq!(plain.js, inferred.js);
    assert_eq!(plain.rust, inferred.rust);
    let ts = inferred.declaration;
    for expected in [
        r#""displayName"?: string | null"#,
        r#""code"?: number"#,
        r#""tag"?: unknown"#,
    ] {
        assert!(ts.contains(expected), "{ts}");
    }
    assert!(!ts.contains("secret"));
}

#[test]
fn cyclic_or_custom_types_do_not_poison_siblings() {
    let (root, buffers) = project(&[(
        "lib.rs",
        r#"
        mod model {
            pub struct Manual { pub n: i64 }
            impl serde::Serialize for Manual {}
            pub type Flag = bool;
        }
        pub mod sources {
            use crate::model as domain;
            use self::Loop as Other;
            use self::Other as Loop;
            type A = B;
            type B = A;
            type Deep<T> = Deep<Deep<T>>;
            #[serde(into = "String")]
            struct Opaque { n: i64 }
            struct Record { cycle: A, deep: Deep<bool>, bad: Loop, external: other::String,
                manual: domain::Manual, opaque: Opaque, flag: domain::Flag }
            pub async fn record() -> Result<Record, Error> { todo!() }
        }
    "#,
    )]);
    let types = Resolvers::with_buffers(&root, &buffers);
    let record = &types.functions["record"].ty;
    for key in ["cycle", "deep", "bad", "external", "manual", "opaque"] {
        assert!(
            matches!(types.field(record, key).unwrap().ty, Ty::Unknown),
            "{key}"
        );
    }
    assert_eq!(
        types.field(record, "flag").unwrap().ty.scalar(),
        Some("boolean")
    );
}

#[test]
fn definition_tracks_unsaved_rust_modules_and_the_original_identifier() {
    let page = r#"<script>import { profile } from "$sources";</script>
    <DataSource source={profile} load="server" let:data><p>{data.firstName}</p></DataSource>"#;
    let (root, mut buffers) = project(&[
        ("lib.rs", "pub mod sources; mod model;"),
        (
            "sources/mod.rs",
            "use crate::model::*; pub async fn profile() -> Result<View, Error> {todo!()}",
        ),
        ("model.rs", "pub struct View { pub first_name: bool }"),
        ("routes/index.perk", page),
    ]);
    let path = root.join("src/model.rs");
    for source in [
        "pub struct View { pub first_name: bool }",
        "// é🙂\npub struct View { pub first_name: String }",
    ] {
        buffers.insert(path.clone(), source.into());
        let def = crate::tooling::definition(
            &root,
            &root.join("src/routes/index.perk"),
            &buffers,
            page.find("firstName").unwrap(),
        )
        .unwrap();
        assert_eq!(def.file, path);
        assert_eq!(&source[def.start..def.end], "first_name");
    }
}

#[test]
fn standalone_sources_resolve_sibling_files_and_conservative_serde_fields() {
    let (root, buffers) = project(&[
        (
            "sources.rs",
            "use crate::models::Account; pub async fn me() -> Result<Account, Error> { todo!() }",
        ),
        (
            "models.rs",
            r#"#[serde(rename_all="camelCase")]
            pub struct Account { pub last_seen: Option<String>, #[serde(skip)] pub secret: bool,
            #[serde(with="custom")] pub code: i32 }"#,
        ),
    ]);
    let types = Resolvers::with_buffers(&root, &buffers);
    let account = &types.functions["me"].ty;
    assert!(types.field(account, "secret").is_none());
    assert!(matches!(
        types.field(account, "lastSeen").unwrap().ty,
        Ty::Nullable(_)
    ));
    assert!(matches!(
        types.field(account, "code").unwrap().ty,
        Ty::Unknown
    ));
}

#[test]
fn opaque_serializers_are_unknown_even_when_a_nested_field_is_projected() {
    let types = Resolvers::parse(
        "sources.rs".into(),
        r#"
        struct Payload { pub text: String }
        struct View {
            #[serde(serialize_with = "wire")] pub custom: Payload,
            pub ordinary: Payload,
            pub secret: bool,
        }
        pub async fn profile() -> Result<View, Error> { todo!() }
    "#,
    );
    let ast = crate::parse::parse(
        r#"<script>import { profile } from "$sources"; let show=$state(false)</script>
        <DataSource source={profile} load="server" let:data>
        {#if show}<p>{data.custom.text} {data.ordinary.text}</p>{/if}
        </DataSource>"#,
    )
    .unwrap();
    let opts = crate::Options {
        state_type: "State",
        sources_module: "sources",
    };
    let plain = crate::codegen::generate(&ast, &opts).unwrap();
    let typed = crate::codegen::generate_typed(&ast, &opts, &[], None, &types).unwrap();
    assert_eq!(plain.js, typed.js);
    assert_eq!(plain.rust, typed.rust);
    assert!(
        typed.declaration.contains(r#""custom"?: unknown"#),
        "{}",
        typed.declaration
    );
    assert!(
        typed
            .declaration
            .contains(r#""ordinary"?: { "text"?: string }"#),
        "{}",
        typed.declaration
    );
    assert!(!typed.declaration.contains("secret"));
}
