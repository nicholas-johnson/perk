//! Single-file compiler for the docs playground. Each run has its own Wasm instance.
use super::*;
use std::cell::RefCell;

thread_local! {
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn input(len: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|buf| {
        buf.resize(len, 0);
        buf.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn run() -> usize {
    BUFFER.with_borrow_mut(|buf| {
        let src = std::str::from_utf8(buf).unwrap();
        let result = preview(src)
            .unwrap_or_else(|e| serde_json::json!({"error": e.render("index.perk", src)}));
        *buf = serde_json::to_vec(&result).unwrap();
        buf.len()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn output() -> *const u8 {
    BUFFER.with_borrow(|buf| buf.as_ptr())
}

fn preview(src: &str) -> Result<serde_json::Value, Diag> {
    let opts = Options {
        state_type: "()",
        sources_module: "crate::sources",
    };
    let original = compile_page(src, &opts)?;
    if !original.server_sources.is_empty() || !original.client_sources.is_empty() {
        return Err(Diag::new(
            0,
            "Data sources require a Perk server. Try local $state instead.",
        ));
    }

    // Without rustc there is no initial HTML. Put the entire template inside
    // one reactive block, then use the normal browser runtime to mount it.
    let mut page = parse::parse(src)?;
    css::apply(&mut page.style, page.style_global, &mut page.nodes)
        .map_err(|e| Diag::new(e.pos, e.msg))?;
    page.script
        .get_or_insert_with(Default::default)
        .0
        .push_str("\nlet perkPreviewRoot = $state(true);");
    page.nodes = vec![parse::Node::If {
        id: usize::MAX,
        arm_positions: vec![0],
        branches: vec![(
            expr::Expr::Path {
                root: "perkPreviewRoot".into(),
                segs: vec![],
                pos: 0,
            },
            page.nodes,
        )],
        els: None,
    }];
    let module = codegen::generate(&page, &opts)?.js.unwrap();
    let runtime = runtime_js(true).replace(
        "bind(document.body);",
        &format!(
            "document.body.innerHTML = r.block('b{}', {{}}); bind(document.body);",
            usize::MAX
        ),
    );
    Ok(serde_json::json!({
        "rust": original.rust, "js": original.js, "css": original.css,
        "runtime": runtime, "module": module
    }))
}
