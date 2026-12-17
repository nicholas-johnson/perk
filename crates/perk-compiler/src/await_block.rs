//! Browser promises lower to an ordinary reactive conditional. Rust only sees
//! the literal initial state. The browser runs the task in a tracked effect.
use super::{Diag, Node, Parser, Stop, expr, is_ident};

impl Parser<'_> {
    pub(super) fn await_block(&mut self, task: &str, pos: usize) -> Result<Node, Diag> {
        if self.regions > 0 {
            return Err(Diag::new(
                pos,
                "place a browser promise outside repeated or conditional regions",
            ));
        }
        let bad = || {
            Diag::new(pos, "await a promise or function declared in the page script")
                .help("use a server-loaded DataSource for content that must render without JavaScript")
        };
        let id = self.id();
        let (script, base) = self.page.script.as_ref().ok_or_else(bad)?;
        let browser = crate::script::parse(script, *base)?;
        use oxc_ast::ast::Expression;
        let arena = oxc_allocator::Allocator::default();
        let expression = oxc_parser::Parser::new(&arena, task, oxc_span::SourceType::mjs())
            .parse_expression()
            .map_err(|_| bad())?;
        let head = match expression {
            Expression::Identifier(id) => id.name,
            Expression::CallExpression(call) => match &call.callee {
                Expression::Identifier(id) => id.name,
                _ => return Err(bad()),
            },
            _ => return Err(bad()),
        };
        let declared = |name| !crate::javascript::references(&browser.rest, Some(name)).is_empty();
        if !declared(head.as_str())
            || crate::javascript::references(task, None).iter().any(|r| {
                !browser.state.iter().any(|(name, _)| name == &r.name) && !declared(&r.name)
            })
        {
            return Err(bad());
        }
        let state = format!("__perk_await_{id}");
        if script.contains(&state) {
            return Err(Diag::new(
                pos,
                format!("reserved promise binding `{state}`"),
            ));
        }
        let (pending, end) = self.region()?;
        let Stop::Then(name, at) = end else {
            return Err(Diag::new(pos, "expected `{:then value}` in `{#await}`"));
        };
        let bind = |nodes: &mut [Node], name: String, at| {
            if name.is_empty() {
                return Ok(());
            }
            if !is_ident(&name) {
                return Err(Diag::new(at, "expected a single promise branch identifier"));
            }
            let value = expr::parse(&format!("{state}.value"), at)?;
            crate::lower::substitute(nodes, &[(name, value)].into(), &mut vec![])
        };
        let (mut resolved, end) = self.region()?;
        bind(&mut resolved, name, at)?;
        let (failure, end) = if let Stop::Catch(name, at) = end {
            let (mut rejected, end) = self.region()?;
            bind(&mut rejected, name, at)?;
            (Some(rejected), end)
        } else {
            (None, end)
        };
        if !matches!(end, Stop::EndAwait(_)) {
            return Err(Diag::new(pos, "expected `{/await}`"));
        }

        // Capture synchronous throws as rejections. The cleanup invalidates
        // older results both on input changes and when navigating away.
        let report = if failure.is_none() {
            "console.error(value);"
        } else {
            ""
        };
        let (script, _) = self.page.script.as_mut().unwrap();
        script.push_str(&format!(
            r#"
;let {state} = $state({{status: 0, value: null}});
$effect(() => {{
    let {state}_active = true;
    {state} = {{status: 0}};
    (async () => ({task}))().then(
        value => {{ if ({state}_active) {state} = {{status: 1, value}}; }},
        value => {{ if ({state}_active) {{ {report} {state} = {{status: 2, value}}; }} }}
    );
    return () => {{ {state}_active = false; }};
}});
"#
        ));
        Ok(Node::If {
            id,
            arm_positions: vec![pos; 3],
            branches: vec![
                (expr::parse(&format!("{state}.status === 0"), pos)?, pending),
                (
                    expr::parse(&format!("{state}.status === 1"), pos)?,
                    resolved,
                ),
            ],
            els: failure,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{Options, compile_page};
    const OPTIONS: Options = Options {
        state_type: "crate::AppState",
        sources_module: "crate::sources",
    };

    #[test]
    fn promises_are_browser_only_and_escape_resolved_values() {
        let src = r#"<script>const task = Promise.resolve("value");</script>
            {#await task}Loading{:then result}<p>{result}</p>{/await}"#;
        let page = compile_page(src, &OPTIONS).unwrap();
        assert!(page.rust.contains("Loading") && !page.rust.contains("Promise.resolve"));
        let js = page.js.unwrap();
        assert!(js.contains("Promise.resolve") && js.contains("r.esc("));
        for invalid in [
            src.replace("{result}", "{@html result}"),
            src.replace("await task", "await unknown()"),
            src.replace("{:then result}", "{:catch result}"),
            src.replace("{#await task}", "{#if true}{#await task}") + "{/if}",
            src.replace(
                "const task = Promise.resolve(\"value\");",
                "import {task} from '$sources';",
            ),
        ] {
            assert!(compile_page(&invalid, &OPTIONS).is_err(), "{invalid}");
        }
    }
}
