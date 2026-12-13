//! A host for a `.native.perk` document.
//!
//! The compiler emits `DOCUMENT` as JSON. This module draws that document.
//! [`html`] is the reference host. [`swiftui`] and [`compose`] are the iOS
//! and Android targets: they print the same tree in each toolkit. A web
//! reader is a page, not one of these screens.

use serde_json::Value;

/// The reference host: an HTML document of the widgets.
pub fn html(document: &str) -> Result<String, String> {
    let doc = parse(document)?;
    let mut body = String::new();
    render_list(doc.get("tree").unwrap_or(&Value::Null), &mut body, Target::Html);
    Ok(format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Perk</title></head>\n<body>\n{body}</body>\n</html>\n"
    ))
}

/// SwiftUI source for the same document.
pub fn swiftui(document: &str) -> Result<String, String> {
    let doc = parse(document)?;
    let mut body = String::new();
    render_list(doc.get("tree").unwrap_or(&Value::Null), &mut body, Target::Swift);
    Ok(format!("import SwiftUI\n\nstruct PerkScreen: View {{\n    var body: some View {{\n{body}    }}\n}}\n"))
}

/// Jetpack Compose source for the same document.
pub fn compose(document: &str) -> Result<String, String> {
    let doc = parse(document)?;
    let mut body = String::new();
    render_list(doc.get("tree").unwrap_or(&Value::Null), &mut body, Target::Compose);
    Ok(format!("import androidx.compose.runtime.Composable\nimport androidx.compose.material3.*\nimport androidx.compose.foundation.*\n\n@Composable\nfun PerkScreen() {{\n{body}}}\n"))
}

#[derive(Clone, Copy)]
enum Target {
    Html,
    Swift,
    Compose,
}

fn parse(document: &str) -> Result<Value, String> {
    serde_json::from_str(document).map_err(|e| format!("the screen document is not JSON: {e}"))
}

fn render_list(nodes: &Value, out: &mut String, target: Target) {
    let Some(list) = nodes.as_array() else { return };
    for node in list {
        render_node(node, out, target);
    }
}

fn render_node(node: &Value, out: &mut String, target: Target) {
    if let Some(text) = node.get("text").and_then(Value::as_str) {
        push_text(out, text, target);
        return;
    }
    if let Some(expr) = node.get("expr") {
        push_text(out, &expr_label(expr), target);
        return;
    }
    if let Some(arms) = node.get("if").and_then(Value::as_array) {
        if let Some(then) = arms.first().and_then(|a| a.get("then")) {
            render_list(then, out, target);
        }
        return;
    }
    if let Some(body) = node.get("body") {
        render_list(body, out, target);
        return;
    }
    if let Some(children) = node.get("children") {
        if node.get("source").is_some() {
            render_list(children, out, target);
            return;
        }
    }
    let Some(widget) = node.get("widget").and_then(Value::as_str) else { return };
    match target {
        Target::Html => html_widget(widget, node, out),
        Target::Swift => swift_widget(widget, node, out),
        Target::Compose => compose_widget(widget, node, out),
    }
}

fn html_widget(widget: &str, node: &Value, out: &mut String) {
    let (tag, style) = match widget {
        "Row" => ("div", "display:flex;flex-direction:row"),
        "Stack" | "Screen" => ("div", "display:flex;flex-direction:column"),
        "Scroll" => ("div", "overflow:auto"),
        "List" => ("ul", "list-style:none;padding:0"),
        "Text" => ("p", ""),
        "Button" => ("button", ""),
        "TextField" => ("input", ""),
        "Image" => ("img", ""),
        _ => ("div", ""),
    };
    let attr = html_attr(widget, node);
    out.push_str(&format!("<{tag} data-perk-widget=\"{widget}\""));
    if !style.is_empty() {
        out.push_str(&format!(" style=\"{style}\""));
    }
    out.push_str(&attr);
    if tag == "img" || tag == "input" {
        out.push_str(" />\n");
        return;
    }
    out.push_str(">\n");
    if let Some(children) = node.get("children") {
        render_list(children, out, Target::Html);
    }
    out.push_str(&format!("</{tag}>\n"));
}

fn html_attr(widget: &str, node: &Value) -> String {
    let attrs = node.get("attrs").and_then(Value::as_object);
    let mut out = String::new();
    let Some(attrs) = attrs else { return out };
    for (name, value) in attrs {
        let text = attr_text(value);
        let name = match (widget, name.as_str()) {
            ("Image", "src") => "src",
            ("TextField", "placeholder") => "placeholder",
            ("TextField", "value") => "value",
            ("Row" | "Button" | "Text", "href") => "data-href",
            _ => continue,
        };
        out.push_str(&format!(" {name}=\"{}\"", escape(&text)));
    }
    out
}

fn swift_widget(widget: &str, node: &Value, out: &mut String) {
    let name = match widget {
        "Screen" | "Stack" => "VStack",
        "Row" => "HStack",
        "Scroll" => "ScrollView",
        "List" => "List",
        "Text" => "Text",
        "Button" => "Button",
        "TextField" => "TextField",
        "Image" => "Image",
        other => other,
    };
    out.push_str(&format!("        {name} {{\n"));
    if let Some(children) = node.get("children") {
        render_list(children, out, Target::Swift);
    }
    out.push_str("        }\n");
}

fn compose_widget(widget: &str, node: &Value, out: &mut String) {
    let name = match widget {
        "Screen" | "Stack" => "Column",
        "Row" => "Row",
        "Scroll" => "Column",
        "List" => "Column",
        "Text" => "Text",
        "Button" => "Button",
        "TextField" => "OutlinedTextField",
        "Image" => "Image",
        other => other,
    };
    let suffix = if widget == "Scroll" { ".verticalScroll(rememberScrollState())" } else { "" };
    out.push_str(&format!("    {name}{suffix} {{\n"));
    if let Some(children) = node.get("children") {
        render_list(children, out, Target::Compose);
    }
    out.push_str("    }\n");
}

fn push_text(out: &mut String, text: &str, target: Target) {
    match target {
        Target::Html => out.push_str(&escape(text)),
        Target::Swift => out.push_str(&format!("            Text(\"{}\")\n", swift_escape(text))),
        Target::Compose => out.push_str(&format!("        Text(\"{}\")\n", swift_escape(text))),
    }
}

fn expr_label(expr: &Value) -> String {
    if let Some(path) = expr.get("path").and_then(Value::as_array) {
        let parts: Vec<&str> = path.iter().filter_map(Value::as_str).collect();
        return format!("{{{}}}", parts.join("."));
    }
    if let Some(s) = expr.get("lit").and_then(Value::as_str) {
        return s.to_owned();
    }
    if let Some(n) = expr.get("num") {
        return n.to_string();
    }
    if expr.get("null").is_some() {
        return String::new();
    }
    String::new()
}

fn attr_text(value: &Value) -> String {
    if let Some(s) = value.get("lit").and_then(Value::as_str) {
        return s.to_owned();
    }
    expr_label(value)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn swift_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{"state":{"title":{"lit":"Ada"}},"style":"Screen { padding: 16; }","tree":[{"widget":"Screen","attrs":{},"on":{},"children":[{"widget":"Stack","attrs":{},"on":{},"children":[{"widget":"Text","attrs":{},"on":{},"children":[{"text":"Hello"}]},{"widget":"Row","attrs":{"href":{"lit":"/work"}},"on":{},"children":[{"widget":"Image","attrs":{"src":{"lit":"/cover.jpg"}},"on":{},"children":[]},{"widget":"TextField","attrs":{"placeholder":{"lit":"Title"},"value":{"path":["title"]}},"on":{},"children":[]}]},{"widget":"Scroll","attrs":{},"on":{},"children":[{"widget":"List","attrs":{},"on":{},"children":[{"widget":"Button","attrs":{},"on":{},"children":[{"text":"Save"}]}]}]}]}]}]}"#;

    #[test]
    fn the_reference_host_draws_every_widget() {
        let page = html(DOC).unwrap();
        for widget in ["Screen", "Stack", "Text", "Row", "Image", "TextField", "Scroll", "List", "Button"] {
            assert!(page.contains(&format!("data-perk-widget=\"{widget}\"")), "{widget} missing: {page}");
        }
        assert!(page.contains("Hello") && page.contains("/cover.jpg") && page.contains("Title"), "{page}");
    }

    #[test]
    fn ios_and_android_targets_use_the_same_document() {
        let swift = swiftui(DOC).unwrap();
        let kotlin = compose(DOC).unwrap();
        assert!(swift.contains("import SwiftUI") && swift.contains("Text(\"Hello\")") && swift.contains("TextField"), "{swift}");
        assert!(kotlin.contains("@Composable") && kotlin.contains("Text(\"Hello\")") && kotlin.contains("OutlinedTextField"), "{kotlin}");
    }
}
