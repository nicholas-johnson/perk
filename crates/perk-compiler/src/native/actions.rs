//! A finite, checked action language. No user script is executed on the device.
use super::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
pub(super) type Functions = BTreeMap<String, Value>;
type Types = BTreeMap<String, String>;

fn kind(e: &Expr, vars: &Types) -> &'static str {
    match e {
        Expr::Str(_) => "string",
        Expr::Num(_) | Expr::Math(..) => "number",
        Expr::Bool(_) | Expr::Not(_) => "boolean",
        Expr::Obj(_) => "object",
        Expr::List(_) => "list",
        Expr::Path { root, segs, .. } if segs.is_empty() => {
            match vars.get(root).map(String::as_str) {
                Some("string") => "string",
                Some("boolean") => "boolean",
                Some("number") => "number",
                Some("object") => "object",
                Some("list") => "list",
                _ => "dynamic",
            }
        }
        _ => "dynamic",
    }
}

fn encode(e: &Expr) -> Value {
    serde_json::from_str(&expr_json(e)).expect("compiler expression")
}
fn symbols(state: &[(String, Expr)], names: &[String]) -> Types {
    let mut vars: Types = names
        .iter()
        .map(|n| (n.clone(), "dynamic".into()))
        .collect();
    for (n, e) in state {
        vars.insert(n.clone(), kind(e, &vars).into());
    }
    vars
}

struct Parser<'a> {
    src: &'a str,
    base: usize,
    ts: Vec<script::Tok>,
    i: usize,
    vars: Types,
    result: String,
    schemas: BTreeMap<String, Value>,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str, base: usize, vars: Types) -> Result<Self, Diag> {
        Ok(Self {
            src,
            base,
            ts: script::tokenize(src, true).map_err(|(n, m)| Diag::new(base + n, m))?,
            i: 0,
            vars,
            result: "void".into(),
            schemas: BTreeMap::new(),
        })
    }
    fn word(&self) -> &'a str {
        self.ts
            .get(self.i)
            .map_or("", |t| &self.src[t.start..t.end])
    }
    fn pos(&self) -> usize {
        self.base + self.ts.get(self.i).map_or(self.src.len(), |t| t.start)
    }
    fn take(&mut self, w: &str) -> bool {
        if self.word() == w {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn need(&mut self, w: &str) -> Result<(), Diag> {
        if self.take(w) {
            Ok(())
        } else {
            Err(Diag::new(
                self.pos(),
                format!("expected {w} in native action"),
            ))
        }
    }
    fn ident(&mut self) -> Result<&'a str, Diag> {
        let n = self.word();
        if !is_ident(n) {
            return Err(Diag::new(self.pos(), "expected a name in native action"));
        }
        self.i += 1;
        Ok(n)
    }
    fn span(&mut self, stops: &[&str], line: bool) -> Result<&'a str, Diag> {
        let start = self.i;
        let t = self
            .ts
            .get(start)
            .ok_or_else(|| Diag::new(self.pos(), "expected an expression"))?;
        while let Some(u) = self.ts.get(self.i) {
            if u.depth < t.depth
                || u.depth == t.depth
                    && (stops.contains(&self.word()) || line && u.nl_before && self.i > start)
            {
                break;
            }
            self.i += 1;
        }
        if start == self.i {
            return Err(Diag::new(self.pos(), "empty expression in native action"));
        }
        Ok(&self.src[t.start..self.ts[self.i - 1].end])
    }
    fn validate(&self, e: &Expr, ty: &str, pos: usize) -> Result<(), Diag> {
        for root in e.roots() {
            if !self.vars.contains_key(&root) {
                return Err(Diag::new(
                    pos,
                    format!("unknown native action variable {root}"),
                ));
            }
        }
        fn fields(v: &Value, schemas: &BTreeMap<String, Value>, pos: usize) -> Result<(), Diag> {
            if let Some(p) = v["path"].as_array()
                && p.len() > 2
                && p[1] == "data"
                && let Some(schema) = p[0].as_str().and_then(|n| schemas.get(n))
                && let Some(field) = p[2].as_str()
                && schema.get(field).is_none()
            {
                return Err(Diag::new(pos, format!("undeclared response field {field}")));
            }
            match v {
                Value::Object(o) => {
                    for t in o.values() {
                        fields(t, schemas, pos)?
                    }
                }
                Value::Array(xs) => {
                    for t in xs {
                        fields(t, schemas, pos)?
                    }
                }
                _ => {}
            }
            Ok(())
        }
        if !self.schemas.is_empty() {
            fields(&encode(e), &self.schemas, pos)?
        }
        let actual = kind(e, &self.vars);
        if !matches!(actual, "dynamic") && ty != "dynamic" && actual != ty {
            return Err(Diag::new(pos, format!("expected {ty}, got {actual}")));
        }
        Ok(())
    }
    fn expr(&mut self, stops: &[&str], line: bool, ty: &str) -> Result<Expr, Diag> {
        let at = self.pos();
        let e = if self.take("[") {
            let mut items = Vec::new();
            while self.word() != "]" {
                items.push(self.expr(&[",", "]"], false, "dynamic")?);
                if !self.take(",") {
                    break;
                }
            }
            self.need("]")?;
            Expr::List(items)
        } else if self.take("{") {
            let mut entries = vec![];
            while self.word() != "}" {
                let name = self.ident()?;
                let v = if self.take(":") {
                    self.expr(&[",", "}"], false, "dynamic")?
                } else {
                    expr::parse(name, at)?
                };
                self.validate(&v, "dynamic", at)?;
                entries.push((name.to_owned(), v));
                if !self.take(",") {
                    break;
                }
            }
            self.need("}")?;
            Expr::Obj(entries)
        } else {
            expr::parse(self.span(stops, line)?, at)?
        };
        self.validate(&e, ty, at)?;
        Ok(e)
    }
    fn annotation(&mut self) -> Result<&'static str, Diag> {
        let name = self.ident()?;
        let ty = match name {
            "string" => "string",
            "number" => "number",
            "boolean" => "boolean",
            "object" | "record" => "object",
            "list" => "list",
            "void" => "void",
            _ => {
                return Err(Diag::new(
                    self.pos(),
                    "expected a scalar, object or list type",
                ));
            }
        };
        if self.take("[") {
            self.need("]")?;
            Ok("list")
        } else {
            Ok(ty)
        }
    }
    fn operation(&mut self) -> Result<Value, Diag> {
        let at = self.pos();
        let name = self.ident()?;
        let types: &[&str] = match name {
            "$command" | "$dispatch" | "$native" | "$put" | "$query" => &["string", "object"],
            "$upload" => &["string", "string"],
            "$resolve" => &["string", "string", "string"],
            "$delete" => &["string", "string", "number"],
            "$copy" | "$share" | "$refresh" | "$navigate" | "$sync" | "$read" => &["string"],
            "$location" | "$lock" | "$haptic" | "$biometric" | "$stopLocation"
            | "$locationStatus" => &[],
            "$directions" | "$notify" | "$startLocation" | "$playAudio" | "$audioControl" => {
                &["object"]
            }
            "$cancelTransfer" | "$retryTransfer" | "$discardFile" => &["string", "string"],
            "$cancelNotification" => &["string"],
            "$calendar" => &["object"],
            _ => return Err(Diag::new(at, format!("unknown native operation {name}"))),
        };
        self.need("(")?;
        let mut args = vec![];
        for (i, t) in types.iter().enumerate() {
            if i > 0 {
                self.need(",")?
            }
            let e = self.expr(&[",", ")"], false, t)?;
            if i == 0
                && matches!(
                    name,
                    "$command"
                        | "$upload"
                        | "$native"
                        | "$dispatch"
                        | "$put"
                        | "$delete"
                        | "$sync"
                        | "$resolve"
                        | "$read"
                        | "$refresh"
                        | "$query"
                        | "$cancelTransfer"
                        | "$retryTransfer"
                        | "$discardFile"
                )
            {
                let Expr::Str(s) = &e else {
                    return Err(Diag::new(at, "operation target must be a literal"));
                };
                if (s.is_empty() && name != "$refresh")
                    || matches!(name, "$command" | "$upload")
                        && (!s.starts_with('/') || s.starts_with("//") || s.contains('\\'))
                {
                    return Err(Diag::new(at, "invalid native operation target"));
                }
            }
            args.push(encode(&e));
        }
        if name == "$delete" && self.take(",") {
            let pending = self.expr(&[")"], false, "string")?;
            args.push(encode(&pending));
        }
        if name == "$upload" {
            if self.word() == "," && self.ts.get(self.i + 1).is_some_and(|t| self.src[t.start..t.end].starts_with('{')) {
                self.need(",")?;
                args.push(encode(&self.expr(&[",", ")"], false, "object")?));
            } else {
                args.push(json!({"obj":[]}));
            }
        }
        let mut op = json!({"effect":&name[1..],"args":args});
        if matches!(name, "$command" | "$dispatch" | "$native" | "$upload")
            && (self.take(",") || name == "$upload" && self.word().starts_with('"'))
        {
            let Expr::Str(contract) = self.expr(&[")"], false, "string")? else {
                return Err(Diag::new(
                    at,
                    "expected a literal result schema like id:string",
                ));
            };
            let fields = extension::fields(&contract, false).map_err(|e| Diag::new(at, e))?;
            op["resultType"] = extension::NativeType::Record(fields).schema();
        }
        self.need(")")?;
        Ok(op)
    }
    fn statement(
        &mut self,
        state: &[(String, Expr)],
        async_fn: bool,
        depth: usize,
    ) -> Result<Value, Diag> {
        let at = self.pos();
        if depth > 32 {
            return Err(Diag::new(at, "native action nesting is too deep"));
        }
        if self.take("if") {
            self.need("(")?;
            let test = self.expr(&[")"], false, "boolean")?;
            self.need(")")?;
            let yes = self.block(state, async_fn, depth + 1)?;
            let no = if self.take("else") {
                self.block(state, async_fn, depth + 1)?
            } else {
                vec![]
            };
            return Ok(json!({"if":encode(&test),"then":yes,"else":no}));
        }
        if self.take("return") {
            let ty = self.result.clone();
            if ty == "void" {
                self.take(";");
                return Ok(json!({"return":true}));
            }
            if self.word() == "trim"
                && self
                    .ts
                    .get(self.i + 1)
                    .is_some_and(|t| &self.src[t.start..t.end] == "(")
            {
                if ty != "string" {
                    return Err(Diag::new(at, "trim returns a string"));
                }
                self.need("trim")?;
                self.need("(")?;
                let value = self.expr(&[")"], false, "string")?;
                self.need(")")?;
                self.take(";");
                return Ok(json!({"return":true,"trimResult":encode(&value)}));
            }
            let e = self.expr(&[";", "}"], true, &ty)?;
            self.take(";");
            return Ok(json!({"return":true,"value":encode(&e)}));
        }
        let local = if self.take("const") {
            let n = self.ident()?;
            if self.vars.contains_key(n) {
                return Err(Diag::new(at, "duplicate action variable"));
            }
            self.need("=")?;
            Some(n)
        } else {
            None
        };
        let waiting = self.take("await");
        if waiting && !async_fn {
            return Err(Diag::new(at, "await requires an async function"));
        }
        let mut step = if !self.word().starts_with('$')
            && self
                .ts
                .get(self.i + 1)
                .is_some_and(|t| &self.src[t.start..t.end] == "(")
        {
            let helper = self.ident()?;
            self.need("(")?;
            let mut args = vec![];
            let mut kinds = vec![];
            while self.word() != ")" {
                let e = self.expr(&[",", ")"], false, "dynamic")?;
                kinds.push(kind(&e, &self.vars));
                args.push(encode(&e));
                if !self.take(",") {
                    break;
                }
            }
            self.need(")")?;
            if let Some(n) = local {
                self.vars.insert(n.into(), "dynamic".into());
            }
            if helper == "trim" && args.len() == 1 && matches!(kinds[0], "string" | "dynamic") {
                json!({"trim":args[0]})
            } else {
                json!({"call":helper,"args":args,"types":kinds,"await":waiting})
            }
        } else if waiting {
            if !async_fn {
                return Err(Diag::new(at, "await requires an async function"));
            }
            self.operation()?
        } else if let Some(n) = local {
            let e = self.expr(&[";", "}"], true, "dynamic")?;
            self.vars.insert(n.into(), kind(&e, &self.vars).into());
            json!({"value":encode(&e)})
        } else {
            let text = self.span(&[";", "}"], true)?;
            let a = parse_handler(text, at)?;
            if !state.iter().any(|(n, _)| n == &a.name) {
                return Err(Diag::new(at, "only $state variables can be assigned"));
            }
            if let Some(e) = &a.expr {
                self.validate(e, &self.vars[&a.name], at)?
            }
            serde_json::from_str(&handler_json(&a, None)).unwrap()
        };
        if let Some(n) = local {
            if let Some(schema) = step.get("resultType") {
                self.schemas.insert(n.into(), schema.clone());
            }
            self.vars.entry(n.into()).or_insert("object".into());
            step["let"] = json!(n);
        }
        self.take(";");
        Ok(step)
    }
    fn block(
        &mut self,
        state: &[(String, Expr)],
        async_fn: bool,
        depth: usize,
    ) -> Result<Vec<Value>, Diag> {
        let outer = self.vars.clone();
        let mut steps = vec![];
        if self.take("{") {
            while !self.take("}") {
                if self.take(";") {
                    continue;
                }
                steps.push(self.statement(state, async_fn, depth)?);
            }
        } else {
            steps.push(self.statement(state, async_fn, depth)?)
        }
        // Use the ordinary trim and return instructions for this shorthand.
        let mut expanded = Vec::new();
        for mut step in steps {
            if let Some(value) = step.get("trimResult") {
                expanded.push(json!({"let":"@return","trim":value}));
                step = json!({"return":true,"value":{"path":["@return"]}});
            }
            expanded.push(step);
        }
        self.vars = outer;
        Ok(expanded)
    }
}

pub(super) fn parse(
    src: &str,
    base: usize,
    state: &[(String, Expr)],
    params: &[String],
) -> Result<Functions, Diag> {
    let mut p = Parser::new(src, base, symbols(state, params))?;
    let mut functions = Functions::new();
    while !p.word().is_empty() {
        if p.take(";") {
            continue;
        }
        let async_fn = p.take("async");
        if !p.take("function") {
            return Err(Diag::new(
                p.pos(),
                "a native view's script can only import sources and components and declare $state or typed functions",
            ));
        }
        let name = p.ident()?;
        if p.vars.contains_key(name) || functions.contains_key(name) {
            return Err(Diag::new(p.pos(), "duplicate native function name"));
        }
        let outer = p.vars.clone();
        p.need("(")?;
        let mut inputs = vec![];
        while p.word() != ")" {
            let n = p.ident()?;
            p.need(":")?;
            let t = p.annotation()?;
            if t == "void" || p.vars.insert(n.into(), t.into()).is_some() {
                return Err(Diag::new(
                    p.pos(),
                    "expected a unique parameter typed string, number or boolean",
                ));
            }
            inputs.push(json!({"name":n,"type":t}));
            if !p.take(",") {
                break;
            }
        }
        p.need(")")?;
        p.result = if p.take(":") {
            p.annotation()?.to_owned()
        } else {
            "void".into()
        };
        p.schemas.clear();
        if p.word() != "{" {
            return Err(Diag::new(p.pos(), "expected a function body"));
        }
        let steps = p.block(state, async_fn, 0)?;
        if p.result != "void" && !returns(&steps) {
            return Err(Diag::new(
                p.pos(),
                "typed function must return on all paths",
            ));
        }
        functions.insert(
            name.into(),
            json!({"params":inputs,"steps":steps,"async":async_fn,"result":p.result}),
        );
        p.vars = outer;
    }
    fn returns(steps: &[Value]) -> bool {
        steps.iter().any(|s| {
            s.get("return").is_some()
                || s["then"].as_array().is_some_and(|b| returns(b))
                    && s["else"].as_array().is_some_and(|b| returns(b))
        })
    }
    fn check(
        steps: &Value,
        f: &Functions,
        seen: &mut Vec<String>,
        pos: usize,
        budget: &mut usize,
    ) -> Result<(), Diag> {
        for step in steps.as_array().into_iter().flatten() {
            if *budget == 0 {
                return Err(Diag::new(pos, "excessive native action expansion"));
            }
            *budget -= 1;
            for arm in ["then", "else"] {
                check(&step[arm], f, seen, pos, budget)?
            }
            if let Some(name) = step["call"].as_str() {
                let function = f
                    .get(name)
                    .ok_or_else(|| Diag::new(pos, format!("unknown native helper {name}")))?;
                if seen.len() >= 32 || seen.iter().any(|n| n == name) {
                    return Err(Diag::new(pos, "recursive native helper call"));
                }
                let args = step["types"].as_array().unwrap();
                let params = function["params"].as_array().unwrap();
                if args.len() != params.len()
                    || args
                        .iter()
                        .zip(params)
                        .any(|(a, b)| a != "dynamic" && *a != b["type"])
                    || step["await"] != function["async"]
                    || step.get("let").is_some() && function["result"] == "void"
                {
                    return Err(Diag::new(
                        pos,
                        format!("invalid arguments, await or return type calling {name}"),
                    ));
                }
                seen.push(name.into());
                check(&function["steps"], f, seen, pos, budget)?;
                seen.pop();
            }
        }
        Ok(())
    }
    for (name, f) in &functions {
        check(
            &f["steps"],
            &functions,
            &mut vec![name.clone()],
            base,
            &mut 16384,
        )?;
    }
    Ok(functions)
}

pub(super) fn targets(
    v: &Value,
    stores: &[&str],
    sources: &std::collections::BTreeSet<String>,
) -> Result<(), Diag> {
    if let Some(op) = v["effect"].as_str() {
        let key = v["args"][0]["lit"].as_str().unwrap_or("");
        if matches!(
            op,
            "put"
                | "delete"
                | "sync"
                | "read"
                | "resolve"
                | "query"
                | "cancelTransfer"
                | "retryTransfer"
                | "discardFile"
        ) && !stores.contains(&key)
        {
            return Err(Diag::new(0, format!("unknown collection {key}")));
        }
        if op == "refresh" && !key.is_empty() && !sources.contains(key) {
            return Err(Diag::new(0, format!("unknown source {key}")));
        }
    }
    match v {
        Value::Array(a) => {
            for x in a {
                targets(x, stores, sources)?
            }
        }
        Value::Object(o) => {
            for x in o.values() {
                targets(x, stores, sources)?
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn call(
    functions: &Functions,
    js: &str,
    base: usize,
    known: &[String],
    state: &[(String, Expr)],
    event: &str,
) -> Result<Option<(Value, Vec<Assign>)>, Diag> {
    let js = js.trim();
    let mut names = known.to_vec();
    let mut param = None;
    let src = if let Some(arrow) = js.find("=>") {
        let params = js[..arrow].trim();
        if let Some(inner) = params.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
            let inner = inner.trim();
            if !inner.is_empty() && is_ident(inner) {
                names.push(inner.to_owned());
                param = Some(inner);
            }
            js[arrow + 2..].trim()
        } else {
            js
        }
    } else {
        js
    };
    let name = src.split('(').next().unwrap_or("").trim();
    let Some(f) = functions.get(name) else {
        return Ok(None);
    };
    let mut p = Parser::new(src, base, symbols(state, &names))?;
    p.ident()?;
    let mut args = vec![];
    let mut reads = vec![];
    let inputs = f["params"].as_array().unwrap();
    let explicit = p.take("(");
    if explicit {
        for (i, param) in inputs.iter().enumerate() {
            if i > 0 {
                p.need(",")?
            }
            let e = p.expr(&[",", ")"], false, param["type"].as_str().unwrap())?;
            args.push(encode(&e));
            reads.push(Assign {
                name: name.into(),
                op: "call",
                expr: Some(e),
                param: None,
                field: None,
                key: None,
                key_value: None,
            });
        }
        p.need(")")?;
    } else if inputs.len() > 1
        || !inputs.is_empty()
            && matches!(
                event,
                "onclick" | "ontap" | "onsubmit" | "onconfirm" | "oncancel" | "onlongpress"
            )
    {
        return Err(Diag::new(
            base,
            "provide the typed arguments in an arrow handler",
        ));
    }
    if !p.word().is_empty() {
        return Err(Diag::new(p.pos(), "unexpected text after action"));
    }
    let mut call = json!({"run":name,"args":args,"eventInput":!explicit && !inputs.is_empty()});
    if let Some(param) = param {
        call["param"] = json!(param);
    }
    Ok(Some((call, reads)))
}

#[cfg(test)]
mod tests {
    use crate::tests::compile_tree;
    #[test]
    fn template_contracts() {
        for (script, widget) in [
            (
                r#"async function save(){await $put("missing", {title:"text"})}"#,
                r#"<Button onclick={save}>Save</Button>"#,
            ),
            (
                r#"async function save(){await $refresh("missing")}"#,
                r#"<Button onclick={save}>Save</Button>"#,
            ),
            (
                r#"let v=$state(false)
             function foo(n:number){v=true}"#,
                r#"<Toggle label="Toggle" value={v} oninput={foo}/>"#,
            ),
            (
                r#"let v=$state("")
             async function save(){const res=await $command("/save",{v},"id:number")
             v=res.data.missing}"#,
                r#"<Button onclick={save}>Save</Button>"#,
            ),
            (
                r#"let sel=$state("a")
             let options=$state(["a","b"])
             let labels=$state(["Alice"])"#,
                r#"<Picker label="x" options={options} labels={labels} bind:value={sel}/>"#,
            ),
        ] {
            let source = format!("<script>\n{script}\n</script>\n<Screen>{widget}</Screen>");
            assert!(
                compile_tree("bad-mobile", &[("index.native.perk", &source)]).is_err(),
                "{source}"
            );
        }
        let onend = r#"<script>
            let more=$state(false)
            function threadEnd(atEnd:boolean){more=!atEnd}
        </script>
        <Screen><Scroll onend={(atEnd) => threadEnd(atEnd)}><Text>End</Text></Scroll></Screen>"#;
        let tree = compile_tree("scroll-end-call", &[("index.native.perk", onend)]).unwrap();
        assert!(tree.screens.contains("\"param\":\"atEnd\""), "{}", tree.screens);
        assert!(tree.screens.contains("\"inputType\":\"boolean\""), "{}", tree.screens);
        let refresh_all = r#"<script>
            async function reload(){await $refresh("")}
        </script>
        <Screen><Button onclick={reload}>Reload</Button></Screen>"#;
        compile_tree("refresh-all", &[("index.native.perk", refresh_all)]).unwrap();
        let screen = r#"<script>
            import RowEditor from "$lib/RowEditor.native.perk"
            let path=$state("/docs/file")
        </script>
        <Screen><RowEditor/><RowEditor/><Download label="File" src={path}/></Screen>"#;
        let editor = r#"<script>
            let text=$state("")
            function clean(s:string):string {return trim(s)}
            function save() {const value=clean(text)
                text=value}
        </script>
        <Button onclick={save}>{text}</Button>"#;
        let tree = compile_tree(
            "two-editors",
            &[
                ("index.native.perk", screen),
                ("lib/RowEditor.native.perk", editor),
            ],
        )
        .unwrap();
        assert!(tree.screens.matches("trim").count() >= 2);
    }
}
