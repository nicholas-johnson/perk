//! Lexical native read and write analysis. Keep references tied to their
//! declarations until both the HTTP projection and document have been built.
use super::*;
use crate::codegen::{Shape, full_paths};
use crate::parse::{Element, Load};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Plan {
    pub requires_v2: bool,
    pub shapes: BTreeMap<String, Shape>,
    pub facts: Vec<Value>,
    sources: Vec<Source>,
    targets: Vec<Target>,
}
struct Source {
    id: usize,
    name: String,
    label: String,
    context: Context,
    pos: usize,
    explicit: bool,
}

struct Target {
    id: usize,
    attr: String,
    label: String,
    pos: usize,
    context: Context,
}

#[derive(Clone, Default)]
struct Context {
    components: Vec<String>,
    rows: Vec<usize>,
    parents: Vec<usize>,
    aliases: Vec<(String, Option<(String, Vec<String>)>)>,
}
impl Context {
    fn field(&self, root: &str, segs: &[String]) -> Option<(String, Vec<String>)> {
        let (source, mut path) = self.aliases.iter().rev().find(|a| a.0 == root)?.1.clone()?;
        path.extend_from_slice(segs);
        Some((source, path))
    }
}

pub(super) fn locals(e: &Element) -> Vec<&str> {
    e.attrs
        .iter()
        .filter_map(|a| match &a.value {
            AttrValue::Parts(p) => match p.as_slice() {
                [Part::Expr(Expr::Path { root, .. })] => Some(root.as_str()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn expression(e: &Expr) -> Value {
    serde_json::from_str(&expr_json(e)).expect("native expression")
}
impl Plan {
    fn read(&mut self, ctx: &Context, e: &Expr, reason: &str, pos: usize) -> Vec<String> {
        let mut paths = vec![];
        full_paths(e, &mut paths);
        let mut dependencies = vec![];
        for (root, segs, at) in paths {
            // The first operand can come from a prop at the call site, while
            // later operands refer to a row declared inside the component.
            // Handler offsets are relative to the attribute, so use its span.
            let pos = if matches!(reason, "condition" | "text") { at } else { pos };
            if let Some((source, path)) = ctx.field(root, segs) {
                self.shapes.entry(source.clone()).or_default().read(&path);
                self.facts
                    .push(json!({"kind":"read","source":source,"path":path,"reason":reason,"pos":pos,"component":ctx.components}));
                if !dependencies.contains(&source) {
                    dependencies.push(source);
                }
            }
        }
        dependencies
    }

    fn walk(&mut self, nodes: &[Node], ctx: &Context, handlers: &Handlers) -> Result<(), Diag> {
        for node in nodes {
            match node {
                Node::Expr { expr, .. } => {
                    self.read(ctx, expr, "text", expr_pos(expr));
                }
                Node::Element(e) if e.tag.starts_with('\0') => {
                    let mut inner = ctx.clone();
                    self.requires_v2 = true;
                    inner.components.push(format!("{}@{}", &e.tag[1..], e.id));
                    self.facts.push(json!({"kind":"component","component":inner.components,"pos":e.pos,"locals":locals(e),"rowDepth":ctx.rows.len()}));
                    self.walk(&e.children, &inner, handlers)?;
                }
                Node::Element(e) => {
                    for attr in &e.attrs {
                        match &attr.value {
                            AttrValue::Parts(parts) => {
                                for p in parts {
                                    if let Part::Expr(expr) = p {
                                        self.read(ctx, expr, &attr.name, attr.pos);
                                    }
                                }
                            }
                            AttrValue::Object { entries } => {
                                for (_, expr) in entries {
                                    self.read(ctx, expr, &attr.name, attr.pos);
                                }
                            }
                            AttrValue::Handler { .. } => {
                                for step in &handlers.assignments[&(e.id, attr.name.clone())] {
                                    let mut inner = ctx.clone();
                                    if let Some(name) = &step.param {
                                        inner.aliases.push((name.clone(), None));
                                    }
                                    if let Some(expr) = &step.expr {
                                        self.read(&inner, expr, &attr.name, attr.pos);
                                    }
                                    self.facts.push(json!({"kind":"write","component":ctx.components,"pos":attr.pos,"event":attr.name,"target":step.name}));
                                }
                            }
                            AttrValue::Static(label)
                                if e.tag == "Button" && matches!(attr.name.as_str(), "refresh" | "invalidate" | "more") =>
                            {
                                self.targets.push(Target {
                                    id: e.id,
                                    attr: attr.name.clone(),
                                    label: label.clone(),
                                    pos: attr.pos,
                                    context: ctx.clone(),
                                });
                            }
                            AttrValue::Static(label) if e.tag == "Button" && attr.name == "result" => {
                                self.facts.push(
                                    json!({"kind":"write","component":ctx.components,"pos":attr.pos,"event":"result","target":label}),
                                );
                            }
                            _ => {}
                        }
                    }
                    self.walk(&e.children, ctx, handlers)?;
                }
                Node::If { branches, els, .. } => {
                    for (e, body) in branches {
                        self.read(ctx, e, "condition", expr_pos(e));
                        self.walk(body, ctx, handlers)?;
                    }
                    if let Some(body) = els {
                        self.walk(body, ctx, handlers)?;
                    }
                }
                Node::Each {
                    id,
                    expr,
                    item,
                    index,
                    key,
                    body,
                    pos,
                    ..
                } => {
                    let mut inner = ctx.clone();
                    inner.rows.push(*id);
                    let field = if let Expr::Path { root, segs, .. } = expr {
                        ctx.field(root, segs)
                    } else {
                        None
                    };
                    if let Some((source, path)) = &field {
                        self.shapes.entry(source.clone()).or_default().touch(path);
                        self.facts.push(json!({"kind":"read","source":source,"path":path,"reason":"iteration","pos":pos,"component":ctx.components}));
                    }
                    inner.aliases.push((item.clone(), field));
                    if let Some(index) = index {
                        inner.aliases.push((index.clone(), None));
                    }
                    if let Some(e) = key {
                        self.read(&inner, e, "key", *pos);
                    }
                    let start = self.facts.len();
                    self.walk(body, &inner, handlers)?;
                    if key.is_none()
                        && self.facts[start..]
                            .iter()
                            .any(|f| f["locals"].as_array().is_some_and(|a| !a.is_empty()) || f["kind"] == "source")
                    {
                        return Err(
                            Diag::new(*pos, "a stateful component or data source inside each needs a stable row key")
                                .help("use {#each items as item (item.id)}"),
                        );
                    }
                }
                Node::Source {
                    id,
                    source,
                    load,
                    views,
                    bind,
                    body,
                    args,
                    pos,
                    ..
                } => {
                    self.shapes.entry(source.clone()).or_default();
                    let mut deps = vec![];
                    let mut arguments = BTreeMap::new();
                    for (key, e) in args {
                        deps.extend(self.read(ctx, e, &format!("argument {key} of {source}"), *pos));
                        arguments.insert(key, expression(e));
                    }
                    let mut inner = ctx.clone();
                    inner.parents.push(*id);
                    inner.aliases.push((bind.clone(), Some((source.clone(), vec![]))));
                    if let Some(e) = &views.interval {
                        self.requires_v2 = true;
                        validate_interval(e, *pos)?;
                        self.read(&inner, e, "poll", *pos);
                    }
                    let label = views.alias.as_ref().unwrap_or(source);
                    self.sources.push(Source {
                        id: *id,
                        name: source.clone(),
                        label: label.clone(),
                        context: ctx.clone(),
                        pos: *pos,
                        explicit: views.alias.is_some(),
                    });
                    self.facts.push(json!({"kind":"source","id":id,"source":source,"label":label,"pos":pos,"component":ctx.components,
                        "load":if *load==Load::Client {"client"}else{"server"},"args":arguments,"dependencies":deps,"status":views.status,
                        "poll":views.interval.as_ref().map(expression).unwrap_or(json!(views.poll)),"perRow":!ctx.rows.is_empty(),"hideStale":views.hide_stale}));
                    self.walk(body, &inner, handlers)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn validate_interval(e: &Expr, pos: usize) -> Result<(), Diag> {
    match e {
        Expr::Cond(_, a, b) => {
            validate_interval(a, pos)?;
            validate_interval(b, pos)
        }
        Expr::Num(n) if n.fract() != 0. || !(1.0..=86400.0).contains(n) => {
            Err(Diag::new(pos, "poll needs 1–86400 whole seconds or null"))
        }
        Expr::Bool(_) | Expr::Str(_) | Expr::List(_) | Expr::Obj(_) => Err(Diag::new(pos, "poll needs 1–86400 whole seconds or null")),
        _ => Ok(()),
    }
}

pub(crate) fn resolve(nodes: &mut [Node], handlers: &Handlers) -> Result<Plan, Diag> {
    let mut plan = Plan::default();
    plan.walk(nodes, &Context::default(), handlers)?;
    let mut names = BTreeMap::new();
    for s in &plan.sources {
        let repeated = plan.sources.iter().any(|t| t.id != s.id && t.label == s.label);
        if s.explicit
            && plan
                .sources
                .iter()
                .any(|t| t.id != s.id && t.label == s.label && t.context.components == s.context.components)
        {
            return Err(Diag::new(s.pos, format!("duplicate source alias '{}'", s.label)));
        }
        let mut handle = if repeated {
            format!("{}@{}", s.name, s.id)
        } else {
            s.label.clone()
        };
        if !s.context.rows.is_empty() {
            handle.push_str(&format!("#{}", s.context.rows.len()));
        }
        plan.requires_v2 |= handle != s.name;
        names.insert(s.id, handle);
    }
    for fact in &mut plan.facts {
        if let Some(id) = fact["id"].as_u64() {
            fact["instance"] = json!(names[&(id as usize)]);
        }
    }
    let mut actions = BTreeMap::new();
    for t in &plan.targets {
        let mut candidates: Vec<_> = plan
            .sources
            .iter()
            .filter(|s| s.label == t.label && t.context.rows.starts_with(&s.context.rows))
            .collect();
        let rank = |s: &&Source| {
            (
                t.context.parents.iter().rposition(|id| *id == s.id),
                s.context
                    .components
                    .iter()
                    .zip(&t.context.components)
                    .take_while(|(a, b)| a == b)
                    .count(),
                s.context.rows.len(),
            )
        };
        let best = candidates.iter().map(rank).max();
        candidates.retain(|s| Some(rank(s)) == best);
        let [target] = candidates.as_slice() else {
            let sites = candidates
                .iter()
                .map(|s| format!("{} at byte {}", s.context.components.join("/"), s.pos))
                .collect::<Vec<_>>()
                .join(", ");
            return Err(Diag::new(
                t.pos,
                format!("{} target '{}' is ambiguous or outside the row ({sites})", t.attr, t.label),
            )
            .help("give each DataSource a distinct as=\"name\" and target that name inside its row"));
        };
        let target = &names[&target.id];
        actions.insert((t.id, t.attr.clone()), target.clone());
        plan.facts
            .push(json!({"kind":"action","pos":t.pos,"component":t.context.components,"event":t.attr,"target":target}));
    }
    bind(nodes, &names, &actions);
    Ok(plan)
}

fn bind(nodes: &mut [Node], names: &BTreeMap<usize, String>, actions: &BTreeMap<(usize, String), String>) {
    for n in nodes {
        match n {
            Node::Element(e) => {
                for a in &mut e.attrs {
                    if let Some(target) = actions.get(&(e.id, a.name.clone())) {
                        a.value = AttrValue::Static(target.clone());
                    }
                }
                bind(&mut e.children, names, actions);
            }
            Node::Each { body, .. } => bind(body, names, actions),
            Node::Source {
                id, views, source, body, ..
            } => {
                if names[id] != *source {
                    views.instance = Some(names[id].clone());
                }
                bind(body, names, actions);
            }
            Node::If { branches, els, .. } => {
                for (_, body) in branches {
                    bind(body, names, actions);
                }
                if let Some(body) = els {
                    bind(body, names, actions);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::{Tree, compile_tree};

    fn build(body: &str) -> Result<Tree, String> {
        let page = format!(r#"<script>import {{ book, chapter }} from "$sources";</script><Screen>{body}</Screen>"#);
        compile_tree("native-plan", &[("index.native.perk", &page)])
    }

    #[test]
    fn explicit_source_targets_are_local_and_unambiguous() {
        let both = r#"<DataSource source={book} load="client" as="first" args={{id:"A"}} let:x><Text>{x.id}</Text></DataSource>
            <DataSource source={book} load="client" as="last" args={{id:"B"}} let:y><Text>{y.id}</Text></DataSource>
            <Button refresh="last">Reload</Button>"#;
        let tree = build(both).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&tree.screens).unwrap();
        assert_eq!(manifest["v"], 2);
        assert!(tree.screens.contains(r#""instance":"last""#));
        let ambiguous = both
            .replace(r#"as="first""#, "")
            .replace(r#"as="last""#, "")
            .replace("last", "book");
        assert!(build(&ambiguous).unwrap_err().contains("ambiguous"));
        assert!(
            build(&both.replace("last", "first"))
                .unwrap_err()
                .contains("duplicate source alias")
        );
        assert!(
            build(&format!(
                r#"{both}<DataSource source={{book}} load="server" args={{{{id:"A"}}}} let:z><Text>{{z.id}}</Text></DataSource>"#
            ))
            .unwrap_err()
            .contains("loaded twice")
        );
    }

    #[test]
    fn keyed_rows_and_intervals() {
        let unkeyed = r#"<DataSource source={book} load="server" let:b>{#each b.items as row}
            <DataSource source={chapter} load="client" args={{ id: row.id }} let:c><Text>{c.title}</Text></DataSource>
            {/each}</DataSource>"#;
        assert!(build(unkeyed).unwrap_err().contains("stable row key"));
        for value in ["0", "86401", "1.5", "true", "b.live ? 3 : 0"] {
            let bad =
                format!(r#"<DataSource source={{book}} load="client" poll={{{value}}} let:b><Text>{{b.id}}</Text></DataSource>"#);
            assert!(build(&bad).unwrap_err().contains("poll"), "{value}");
        }
    }

    #[test]
    fn bound_state_in_a_typed_dismissal() {
        let tree = compile_tree("service-dismissal", &[
            ("lib/Closing.native.perk", r#"<script>
              let { message = $bindable() } = $props()
              async function done(id: string) {
                const r = await $dispatch("Editor", { id }, "text:string")
                message = r.data.text
              }
            </script><Sheet open={false} oninput={() => message = ""} ondismiss={() => done("one")}><Text>Editor</Text></Sheet>"#),
            ("index.native.perk", r#"<script>
              import Closing from "$lib/Closing.native.perk"
              let text = $state("")
            </script><Screen><Closing bind:message={text} />
              <Service name="Editor" props="text:string" value-text={text} />
              <Effect watch={text} onrun={() => text = ""} />
            </Screen>"#)
        ]);
        assert!(tree.is_ok(), "{:?}", tree.err());
    }

    #[test]
    fn writable_component_props_follow_the_callers_state() {
        let tree = compile_tree(
            "native-forward",
            &[
                (
                    "lib/Child.native.perk",
                    r#"<script>
                import { book } from "$sources";
                let { phase = $bindable(), save = $bindable() } = $props();
            </script><DataSource source={book} load="client" status="phase" let:b>
                <Button command="/save" fields={{ id: b.id }} result="save">Save</Button>
            </DataSource>"#,
                ),
                (
                    "index.native.perk",
                    r#"<script>
                import Child from "$lib/Child.native.perk";
                let status = $state("loading");
                let result = $state({status:"idle"});
            </script><Screen><Child bind:phase={status} bind:save={result} /></Screen>"#,
                ),
            ],
        )
        .unwrap();
        assert!(tree.screens.contains(r#""status":"status""#));
        assert!(tree.screens.contains(r#""result":{"lit":"result"}"#));
    }
}
