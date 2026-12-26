//! A state seed names a field on a Rust source. Discover the shape from the
//! template before emitting either renderer, so both start with the same data.
use super::*;

impl Gen<'_> {
    pub(super) fn drafts(
        &mut self,
        nodes: &[Node],
        script: &str,
        shapes: &mut BTreeMap<String, Shape>,
    ) -> Result<(), Diag> {
        let mut aliases = Vec::new();
        for (name, value) in &self.state {
            if let Expr::Path { .. } = value {
                // Distinguish draft reads from normal source bindings. A draft
                // may share its source with a larger server-only view.
                aliases.push((name.clone(), Some((format!("@{name}"), vec![]))));
            }
        }
        if aliases.is_empty() {
            return Ok(());
        }
        let mut fields = BTreeMap::new();
        // Handlers may precede the loop. Keep array methods like reverse()
        // out of the projected row fields regardless of template order.
        for list in self.draft_keys.keys() {
            fields.insert(
                format!("@{list}"),
                Shape {
                    iterated: true,
                    ..Shape::default()
                },
            );
        }
        reads(nodes, &mut aliases, &mut fields);
        handler_reads(script, &aliases, &mut fields);
        // Unused declarations must not opt fields into a page's payload.
        self.state.retain(|(name, expr)| {
            !matches!(expr, Expr::Path { .. }) || fields.contains_key(&format!("@{name}"))
        });
        for (name, value) in &self.state {
            let Expr::Path { root, segs, pos } = value else {
                continue;
            };
            self.check_source(root, *pos)?;
            if self.client_sources.contains(root) {
                return Err(Diag::new(
                    *pos,
                    format!("initial state needs `{root}` during server rendering"),
                )
                .help("remove load=\"client\" or use a different source for the initial value"));
            }
            if !self.server_sources.contains(root) {
                self.server_sources.push(root.clone());
                self.uses.insert(
                    root.clone(),
                    SourceUse {
                        native_client: false,
                        args: vec![],
                        canon: canon(&[]),
                    },
                );
            }
            let shape = fields.remove(&format!("@{name}")).unwrap_or_default();
            for map in [&mut self.browser_shapes, &mut *shapes] {
                let mut target = map.entry(root.clone()).or_default();
                for field in segs {
                    target = target.fields.entry(field.clone()).or_default();
                }
                target.merge(&shape);
            }
        }
        Ok(())
    }

    pub(super) fn seeded(&self, source: &str) -> bool {
        self.state
            .iter()
            .any(|(_, e)| matches!(e, Expr::Path { root, .. } if root == source))
    }

    pub(super) fn seed_rust(&self, out: &mut String) {
        for source in self.server_sources.iter().filter(|s| self.seeded(s)) {
            let _ = writeln!(
                out,
                "let __seed_{source} = ::perk::project(&::perk::__private::serde_json::to_value(&src_{source})?, &BROWSER_{source});"
            );
        }
        for (name, value) in &self.state {
            if let Expr::Path { root, segs, .. } = value {
                // Keep the source field checked by rustc even though SSR
                // and the browser initialise from its projected JSON.
                let _ = writeln!(out, "let _ = &src_{root}.{};", snake(&segs[0]));
                let mut path = format!("__seed_{root}");
                for field in segs {
                    let _ = write!(path, "[{}]", rs_str(field));
                }
                let _ = writeln!(
                    out,
                    "let __initial_{name} = ::perk::js::from_projection(&{path});"
                );
            }
        }
    }

    pub(super) fn initial_js(&self, out: &mut String, loading: bool) {
        let mut init = Vec::new();
        let mut seeds = Vec::new();
        for (name, expr) in &self.state {
            let value = if let Expr::Path { root, segs, .. } = expr {
                let mut path = String::new();
                for segment in segs {
                    let _ = write!(path, "?.[{}]", js_str(segment));
                }
                if loading {
                    let key = self
                        .draft_keys
                        .get(name)
                        .map(|k| js_str(k))
                        .unwrap_or("null".into());
                    seeds.push(format!(
                        "[{}, {}, s => s{path} ?? null, {key}]",
                        js_str(name),
                        js_str(root)
                    ));
                }
                format!("structuredClone(__initial[{}]{path} ?? null)", js_str(root))
            } else {
                self.js_val(expr, &vec![], "c").unwrap()
            };
            init.push(format!("{}: {value}", js_str(name)));
        }
        if self
            .state
            .iter()
            .any(|(_, e)| matches!(e, Expr::Path { .. }))
        {
            out.push_str("const __initial = JSON.parse(document.getElementById('perk-payload').textContent).s;\n");
            if loading {
                let _ = writeln!(out, "const __drafts = [{}];", seeds.join(", "));
                out.push_str(include_str!("drafts.js"));
            }
        }
        if let Some(probes) = &self.probes {
            let ids = probes.points.iter().filter(|(_,(_,kind,_))| kind == "state")
                .map(|(id,(_,_,name))| (name,id)).collect::<std::collections::BTreeMap<_,_>>();
            let ids = serde_json::to_string(&ids).unwrap();
            let _ = writeln!(out, "const $s = new Proxy(state({{ {} }}), {{set(target,key,value) {{ const id = ({ids})[key]; if (id) globalThis.__perkHit?.(id); return Reflect.set(target,key,value); }} }});", init.join(", "));
        } else {
            let _ = writeln!(out, "const $s = state({{ {} }});", init.join(", "));
        }
    }
}

/// A bindable list needs a stable, directly readable key such as row.id.
pub(super) fn row_binding(list: &Expr, item: &str, key: Option<&Expr>) -> Binding {
    if let Expr::Path { root, segs, .. } = list
        && segs.is_empty()
        && let Some(Expr::Path {
            root: r,
            segs: fields,
            ..
        }) = key
        && r == item
        && fields.len() == 1
    {
        return Binding::KeyedState {
            list: root.clone(),
            key: fields[0].clone(),
        };
    }
    Binding::StateItem
}

#[cfg(test)]
mod tests {
    use crate::{Options, compile_page};
    const OPTS: Options = Options {
        state_type: "crate::AppState",
        sources_module: "crate::sources",
    };

    #[test]
    fn shared_source_keeps_the_handoff_small() {
        let src = r#"<script>
            import { article as post } from "$sources";
            let draft = $state(post.title);
            let unused = $state(post.internalNote);
        </script>
        <DataSource source={post} load="server" let:data>{data.summary}</DataSource>
        <input bind:value={draft} />"#;
        let page = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.msg));
        assert_eq!(page.server_sources, ["article"]);
        // The separate JSON endpoint has its own resolver call.
        let render = page.rust.split("pub fn render_boxed").next().unwrap();
        assert_eq!(render.matches("::perk::resolve(").count(), 1);
        let projection = page
            .rust
            .lines()
            .find(|s| s.starts_with("static BROWSER_article"))
            .unwrap();
        assert!(projection.contains("title"));
        assert!(!projection.contains("summary"));
        assert!(!page.rust.contains("internalNote"));
        let js = page.js.unwrap();
        assert!(!js.contains("__LOADING__") && !js.contains("__refreshDrafts"));
    }

    #[test]
    fn array_methods_are_not_record_fields() {
        let src = r#"<script>
            import { records } from "$sources";
            let rows = $state(records.items);
        </script>
        <button onclick={() => rows.reverse()}>Reverse</button>
        {#each rows as row (row.id)}{row.title}{/each}"#;
        let page = compile_page(src, &OPTS).unwrap_or_else(|d| panic!("{}", d.msg));
        let projection = page
            .rust
            .lines()
            .find(|s| s.starts_with("static BROWSER_records"))
            .unwrap();
        assert!(projection.contains("title") && !projection.contains("reverse"));
    }

    #[test]
    fn only_direct_keyed_state_loops_ship_the_row_index() {
        let src = r#"<script>let rows = $state([]);</script>
            {#each rows as row, i (row.code)}<input bind:value={row.title}>{i}{/each}"#;
        let page = compile_page(src, &OPTS).unwrap();
        let (js, keyed) = page.browser_preview().unwrap();
        assert!(js.contains(r#"keyed: ["rows", "code"]"#));
        assert!(js.contains("only ?? Array.from") && !js.contains(".find("));

        let plain = r#"<script>let rows = $state([]);</script>
            {#each rows as row}{row.title}{/each}"#;
        let (js, unkeyed) = compile_page(plain, &OPTS).unwrap().browser_preview().unwrap();
        assert!(!js.contains("only ?? Array.from"));
        assert!(unkeyed.runtime < keyed.runtime);
    }

    #[test]
    fn invalid_seeds_and_unstable_row_bindings_are_errors() {
        for (src, message) in [
            (
                "<script>let title = $state(window.name)</script>",
                "imported server source",
            ),
            (
                r#"<script>import { profile } from "$sources"; let x = $state(profile.title);</script>
             <DataSource source={profile} load="client">{data.title}</DataSource>{x}"#,
                "during server rendering",
            ),
            (
                "<script>let rows = $state([])</script>{#each rows as row}<input bind:value={row.title}>{/each}",
                "keyed state row",
            ),
            (
                "<script>let rows = $state([])</script>{#each rows as row (row.id)}<input bind:value={row.id}>{/each}",
                "non-key field",
            ),
        ] {
            let d = compile_page(src, &OPTS).err().expect(src);
            assert!(d.msg.contains(message), "{}", d.msg);
        }
    }
}
