//! Page metadata comes from the latest response. An existing ID keeps its
//! position and original value. A repeated cursor ends pagination.
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn append(old: &Value, mut page: Value) -> Option<Value> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    for row in old["items"]
        .as_array()?
        .iter()
        .chain(page["items"].as_array()?)
    {
        if seen.insert(row["id"].as_str()?.to_owned()) {
            rows.push(row.clone());
        }
    }
    if seen.contains("") {
        return None;
    }
    if page["next"].as_str()? == old["next"].as_str()? {
        page["next"] = json!("");
    }
    page["items"] = json!(rows);
    Some(page)
}

#[test]
fn page_vectors() {
    let old = json!({"items":[{"id":"a","label":"first"}],"next":"token"});
    let cases = [
        json!({"items":[{"id":"a","label":"second"},{"id":"b"},{"id":"b"}],"next":"another"}),
        json!({"items":[{"id":"a"}],"next":"token"}),
        json!({"items":[],"next":""}),
        json!({"items":[{"id":"é"},{"id":"e\u{301}"}],"next":""}),
        json!({"items":[{"id":""}],"next":""}),
        json!({"items":[{}],"next":""}),
    ]
    .map(|page| json!({"previous":old, "page":page, "expected":append(&old,page.clone())}));
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../perk-cli/native/vectors/pages.json");
    let text = serde_json::to_string_pretty(&cases).unwrap() + "\n";
    if std::env::var_os("PERK_BLESS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    assert_eq!(text, std::fs::read_to_string(path).unwrap());
}
