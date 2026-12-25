//! The page `<script>`: `$sources` imports, component imports, `$state`
//! declarations, and the JavaScript left over.
//!
//! The script is tokenized as JavaScript (comments, strings, template
//! literals and regular expressions included), so declarations can span lines,
//! share a line, and omit semicolons. Only top-level statements are read;
//! everything else passes to the browser untouched. Oxc resolves lexical
//! references separately for state rewrites and handler field projections.

use crate::Diag;
use crate::expr::{self, Expr};

/// `import Name from "$lib/….perk"` or a relative `.perk` path.
#[derive(Clone)]
pub struct ComponentImport {
    pub name: String,
    pub spec: String,
    /// Byte offset of the `import` keyword in the file.
    pub pos: usize,
}

/// One name in `import { name } from "$sources"` or `{ name as local }`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceImport {
    /// The resolver, as exported by the sources module.
    pub name: String,
    /// What the page calls it.
    pub local: String,
    /// Byte offset of `name` in the file.
    pub pos: usize,
}

#[derive(Default)]
pub struct Script {
    /// Resolver names imported from `$sources`, in source order, each once.
    pub sources: Vec<String>,
    /// Every `$sources` import with the local name the page uses for it.
    pub source_imports: Vec<SourceImport>,
    /// Default imports of `.perk` components, in source order.
    pub components: Vec<ComponentImport>,
    /// Literal initial values or a field path on an imported server source.
    pub state: Vec<(String, Expr)>,
    /// `let name = literal` at the top level. A component uses these as prop defaults.
    pub defaults: Vec<(String, Expr)>,
    /// Everything else, untouched apart from the removed statements.
    pub rest: String,
}

pub fn parse(src: &str, base: usize) -> Result<Script, Diag> {
    parse_inner(src, base, false).map(|(s, _)| s)
}

/// The script with component imports removed and everything else kept,
/// including `$sources` imports and `$state` declarations. Used for component
/// scripts, which are merged into the page script that imports them.
pub fn without_components(src: &str) -> String {
    match parse_inner(src, 0, false).or_else(|_| parse_inner(src, 0, true)) {
        Ok((_, spans)) => cut(src, &spans),
        Err(_) => src.to_owned(),
    }
}

// ------------------------------------------------------------------ tokens

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Ident,
    Num,
    Str,
    /// One piece of a template literal: from `` ` `` or `}` to `${` or `` ` ``.
    Template,
    Regex,
    Punct,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tok {
    kind: Kind,
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// Bracket nesting around the token. An opening bracket and its closing
    /// partner sit at the outer depth.
    pub(crate) depth: usize,
    /// A line break separates this token from the previous one.
    pub(crate) nl_before: bool,
}

impl Tok {
    fn text<'s>(&self, src: &'s str) -> &'s str {
        &src[self.start..self.end]
    }

    fn is(&self, src: &str, kind: Kind, text: &str) -> bool {
        self.kind == kind && self.text(src) == text
    }

    fn punct(&self, src: &str, text: &str) -> bool {
        self.is(src, Kind::Punct, text)
    }

    fn ident(&self, src: &str, text: &str) -> bool {
        self.is(src, Kind::Ident, text)
    }

    fn is_dot(&self, src: &str) -> bool {
        self.punct(src, ".") || self.punct(src, "?.")
    }
}

/// Keywords after which `/` starts a regular expression, not a division.
const BEFORE_REGEX: [&str; 13] = ["return", "typeof", "instanceof", "in", "of", "new", "delete", "void", "throw", "case", "do", "else", "yield"];

fn ident_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80
}

fn ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b'$' || c == b'#' || c >= 0x80
}

/// Splits JavaScript into tokens. With `strict` unset, an unterminated string,
/// comment, template or regular expression runs to the end of the input and
/// stray brackets are tolerated; with it set, they are errors at the byte
/// offset where the construct starts.
pub(crate) fn tokenize(src: &str, strict: bool) -> Result<Vec<Tok>, (usize, String)> {
    let b = src.as_bytes();
    let mut out: Vec<Tok> = Vec::new();
    // Open brackets, with `$` for a template literal hole.
    let mut stack: Vec<(u8, usize)> = Vec::new();
    let mut i = 0;
    let mut nl = false;
    let fail = |pos: usize, msg: &str| -> Result<(), (usize, String)> { if strict { Err((pos, msg.to_owned())) } else { Ok(()) } };

    // Scans template text from `i` (just past `` ` `` or a hole's `}`).
    // Returns the end offset and whether a hole opened.
    let template = |mut i: usize| -> Option<(usize, bool)> {
        while i < b.len() {
            match b[i] {
                b'\\' => i += 2,
                b'`' => return Some((i + 1, false)),
                b'$' if b.get(i + 1) == Some(&b'{') => return Some((i + 2, true)),
                _ => i += 1,
            }
        }
        None
    };

    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            nl = true;
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        let depth = stack.len();
        let kind;
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            match src[i + 2..].find("*/") {
                Some(e) => {
                    nl |= src[i..i + 2 + e].contains('\n');
                    i = i + 2 + e + 2;
                }
                None => {
                    fail(start, "unterminated comment")?;
                    i = b.len();
                }
            }
            continue;
        } else if c == b'"' || c == b'\'' {
            i += 1;
            loop {
                match b.get(i) {
                    None | Some(b'\n') => {
                        fail(start, "unterminated string")?;
                        break;
                    }
                    Some(&q) if q == c => {
                        i += 1;
                        break;
                    }
                    Some(b'\\') => i += 2,
                    Some(_) => i += 1,
                }
            }
            i = i.min(b.len());
            kind = Kind::Str;
        } else if c == b'`' {
            match template(i + 1) {
                Some((end, hole)) => {
                    i = end;
                    if hole {
                        stack.push((b'$', start));
                    }
                }
                None => {
                    fail(start, "unterminated template literal")?;
                    i = b.len();
                }
            }
            kind = Kind::Template;
        } else if c == b'}' && stack.last().is_some_and(|(o, _)| *o == b'$') {
            let (_, open) = stack.pop().unwrap();
            match template(i + 1) {
                Some((end, hole)) => {
                    i = end;
                    if hole {
                        stack.push((b'$', open));
                    }
                }
                None => {
                    fail(open, "unterminated template literal")?;
                    i = b.len();
                }
            }
            kind = Kind::Template;
        } else if ident_start(c) {
            i += 1;
            while i < b.len() && ident_byte(b[i]) {
                i += 1;
            }
            kind = Kind::Ident;
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let hex = c == b'0' && matches!(b.get(i + 1), Some(b'x' | b'X' | b'b' | b'B' | b'o' | b'O'));
            while i < b.len() {
                let d = b[i];
                if d.is_ascii_alphanumeric() || d == b'_' || d == b'.' {
                    i += 1;
                } else if (d == b'+' || d == b'-') && !hex && matches!(b[i - 1], b'e' | b'E') {
                    i += 1;
                } else {
                    break;
                }
            }
            kind = Kind::Num;
        } else if c == b'/' && regex_allowed(src, out.last()) {
            i += 1;
            let mut class = false;
            loop {
                match b.get(i) {
                    None | Some(b'\n') => {
                        fail(start, "unterminated regular expression")?;
                        break;
                    }
                    Some(b'\\') => i += 2,
                    Some(b'[') => {
                        class = true;
                        i += 1;
                    }
                    Some(b']') => {
                        class = false;
                        i += 1;
                    }
                    Some(b'/') if !class => {
                        i += 1;
                        while i < b.len() && ident_byte(b[i]) {
                            i += 1;
                        }
                        break;
                    }
                    Some(_) => i += 1,
                }
            }
            i = i.min(b.len());
            kind = Kind::Regex;
        } else {
            let rest = &src[i..];
            let len = ["...", "?.", "=>"].iter().find(|p| rest.starts_with(**p) && !(**p == "?." && rest.as_bytes().get(2).is_some_and(u8::is_ascii_digit))).map_or_else(|| rest.chars().next().unwrap().len_utf8(), |p| p.len());
            i += len;
            kind = Kind::Punct;
            let mut depth = depth;
            match c {
                b'{' | b'(' | b'[' => stack.push((c, start)),
                b'}' | b')' | b']' => {
                    let want = match c {
                        b'}' => b'{',
                        b')' => b'(',
                        _ => b'[',
                    };
                    match stack.last() {
                        Some((o, _)) if *o == want => {
                            stack.pop();
                            depth = stack.len();
                        }
                        _ => fail(start, &format!("unexpected `{}`", c as char))?,
                    }
                }
                _ => {}
            }
            out.push(Tok { kind, start, end: i, depth, nl_before: nl });
            nl = false;
            continue;
        }
        out.push(Tok { kind, start, end: i, depth, nl_before: nl });
        nl = false;
    }
    if let Some((o, at)) = stack.first() {
        if *o == b'$' {
            fail(*at, "unterminated template literal")?;
        } else {
            fail(*at, &format!("unclosed `{}`", *o as char))?;
        }
    }
    Ok(out)
}

fn regex_allowed(src: &str, prev: Option<&Tok>) -> bool {
    let Some(p) = prev else { return true };
    match p.kind {
        Kind::Ident => BEFORE_REGEX.contains(&p.text(src)),
        Kind::Num | Kind::Str | Kind::Regex => false,
        Kind::Template => p.text(src).ends_with("${"),
        Kind::Punct => !matches!(p.text(src), ")" | "]"),
    }
}

// ------------------------------------------------------------------ parser

struct Parser<'s> {
    src: &'s str,
    base: usize,
    toks: Vec<Tok>,
    script: Script,
    /// Statements removed from `rest`.
    removed: Vec<(usize, usize)>,
    /// Component imports, which `without_components` removes.
    component_spans: Vec<(usize, usize)>,
}

pub(crate) fn parse_native(src:&str,base:usize) -> Result<Script,Diag> {
    parse_inner(src, base, true).map(|(s,_)|s)
}

fn parse_inner(src: &str, base: usize, native:bool) -> Result<(Script, Vec<(usize, usize)>), Diag> {
    let toks = tokenize(src, true).map_err(|(pos, msg)| Diag::new(base + pos, msg))?;
    let mut p = Parser { src, base, toks, script: Script::default(), removed: Vec::new(), component_spans: Vec::new() };
    p.run()?;
    for (_, value) in &mut p.script.state {
        if let Expr::Path { root, pos, .. } = value {
            let Some(import) = p.script.source_imports.iter().find(|i| i.local == *root) else {
                return Err(Diag::new(*pos, format!("initial state must read an imported server source, found `{root}`"))
                    .help("import a source from \"$sources\" and initialise from a field, for example `let title = $state(article.title)`"));
            };
            *root = import.name.clone();
        }
    }
    if native && src.contains("function") {
        // Validate syntax, keeping parameter annotations for the native action compiler.
        crate::typescript::erase(src,base)?;
    } else {
        crate::javascript::validate(src, base, false)?;
    }
    p.script.rest = cut(src, &p.removed);
    Ok((p.script, p.component_spans))
}

const STATE_HELP: &str = "write `let name = $state(value);` at the top level of the script, outside any function or block";

impl<'s> Parser<'s> {
    fn tok(&self, i: usize) -> Option<&Tok> {
        self.toks.get(i)
    }

    fn text(&self, i: usize) -> &'s str {
        self.toks.get(i).map_or("", |t| t.text(self.src))
    }

    fn at(&self, i: usize) -> usize {
        self.base + self.toks.get(i).map_or(self.src.len(), |t| t.start)
    }

    fn punct(&self, i: usize, p: &str) -> bool {
        self.tok(i).is_some_and(|t| t.punct(self.src, p))
    }

    fn ident(&self, i: usize, name: &str) -> bool {
        self.tok(i).is_some_and(|t| t.ident(self.src, name))
    }

    fn after_dot(&self, i: usize) -> bool {
        i > 0 && self.toks[i - 1].is_dot(self.src)
    }

    fn run(&mut self) -> Result<(), Diag> {
        let mut i = 0;
        while i < self.toks.len() {
            let t = self.toks[i];
            let top = t.depth == 0 && !self.after_dot(i);
            if top && t.ident(self.src, "import") && !self.punct(i + 1, "(") && !self.punct(i + 1, ".") {
                i = self.import(i)?;
                continue;
            }
            if top && matches!(t.text(self.src), "let" | "const" | "var") && t.kind == Kind::Ident && self.is_state_declarator(i + 1) {
                i = self.state_decl(i)?;
                continue;
            }
            if top && t.ident(self.src, "let") && self.tok(i + 1).is_some_and(|n| n.kind == Kind::Ident) && self.punct(i + 2, "=") {
                if let Some(expr) = self.literal_at(i + 3) {
                    self.script.defaults.push((self.text(i + 1).to_owned(), expr));
                }
            }
            if t.ident(self.src, "$state") && !self.after_dot(i) {
                return Err(Diag::new(self.at(i), "`$state(…)` can only initialise a top-level `let`").help(STATE_HELP));
            }
            i += 1;
        }
        Ok(())
    }

    /// `name = $state (` starting at `i`.
    fn is_state_declarator(&self, i: usize) -> bool {
        self.tok(i).is_some_and(|t| t.kind == Kind::Ident) && self.punct(i + 1, "=") && self.ident(i + 2, "$state") && self.punct(i + 3, "(")
    }

    /// Consumes an optional `;` after token `last` and checks the statement
    /// ends there. Returns the index after the statement and its end offset.
    fn end_statement(&self, last: usize, what: &str) -> Result<(usize, usize), Diag> {
        let mut end = self.toks[last].end;
        let mut i = last + 1;
        if self.punct(i, ";") {
            end = self.toks[i].end;
            i += 1;
        } else if let Some(t) = self.tok(i) {
            if !t.nl_before {
                return Err(Diag::new(self.at(i), format!("expected `;` or a new line after {what}")));
            }
        }
        Ok((i, end))
    }

    fn import(&mut self, start: usize) -> Result<usize, Diag> {
        let pos = self.at(start);
        let mut i = start + 1;
        let mut default = None;
        let mut namespace = None;
        let mut named: Vec<(String, String, usize)> = Vec::new();
        let mut has_braces = false;
        if self.tok(i).is_some_and(|t| t.kind == Kind::Str) {
            // `import "spec"`: a side-effect import.
            let spec = unquote(self.text(i));
            if spec == "$sources" || spec.ends_with(".perk") {
                return Err(Diag::new(pos, format!("`import \"{spec}\"` imports nothing")).help(if spec == "$sources" { "name the sources: `import { account } from \"$sources\";`" } else { "name the component: `import Header from \"$lib/Header.perk\";`" }));
            }
            let (next, _) = self.end_statement(i, "the import")?;
            return Ok(next);
        }
        if self.tok(i).is_some_and(|t| t.kind == Kind::Ident) && !self.ident(i, "from") {
            default = Some((self.text(i).to_owned(), self.at(i)));
            i += 1;
            if self.punct(i, ",") {
                i += 1;
            }
        } else if self.ident(i, "from") && self.ident(i + 1, "from") {
            // `import from from "x"`
            default = Some(("from".to_owned(), self.at(i)));
            i += 1;
        }
        if self.punct(i, "*") {
            if !self.ident(i + 1, "as") || self.tok(i + 2).is_none_or(|t| t.kind != Kind::Ident) {
                return Err(Diag::new(self.at(i), "expected `* as name`"));
            }
            namespace = Some(self.text(i + 2).to_owned());
            i += 3;
        } else if self.punct(i, "{") {
            has_braces = true;
            i += 1;
            loop {
                if self.punct(i, "}") {
                    i += 1;
                    break;
                }
                let Some(t) = self.tok(i).copied() else {
                    return Err(Diag::new(self.at(i), "expected `}`"));
                };
                if !matches!(t.kind, Kind::Ident | Kind::Str) {
                    return Err(Diag::new(self.at(i), "expected an imported name"));
                }
                let name = if t.kind == Kind::Str { unquote(t.text(self.src)) } else { t.text(self.src).to_owned() };
                let name_pos = self.at(i);
                i += 1;
                let local = if self.ident(i, "as") {
                    if self.tok(i + 1).is_none_or(|t| t.kind != Kind::Ident) {
                        return Err(Diag::new(self.at(i + 1), "expected a name after `as`"));
                    }
                    let l = self.text(i + 1).to_owned();
                    i += 2;
                    l
                } else {
                    name.clone()
                };
                named.push((name, local, name_pos));
                if self.punct(i, ",") {
                    i += 1;
                } else if !self.punct(i, "}") {
                    return Err(Diag::new(self.at(i), "expected `,` or `}` in the import list"));
                }
            }
        }
        if !self.ident(i, "from") {
            return Err(Diag::new(self.at(i), "expected `from \"…\"`"));
        }
        i += 1;
        if self.tok(i).is_none_or(|t| t.kind != Kind::Str) {
            return Err(Diag::new(self.at(i), "expected a quoted module path after `from`"));
        }
        let spec = unquote(self.text(i));
        let mut last = i;
        // Import attributes: `with { type: "json" }`.
        if (self.ident(i + 1, "with") || self.ident(i + 1, "assert")) && self.punct(i + 2, "{") {
            let d = self.toks[i + 2].depth;
            last = (i + 3..self.toks.len()).find(|&k| self.toks[k].depth == d).unwrap_or(self.toks.len() - 1);
        }
        let (next, end) = self.end_statement(last, "the import")?;
        let span = (self.toks[start].start, end);

        if spec == "$sources" {
            if default.is_some() || namespace.is_some() {
                return Err(Diag::new(pos, "import sources by name").help("write `import { account } from \"$sources\";`, or `import { account as me } from \"$sources\";` to rename one"));
            }
            for (name, local, name_pos) in named {
                if !is_ident(&name) {
                    return Err(Diag::new(name_pos, format!("`{name}` is not a source name")));
                }
                if let Some(prev) = self.script.source_imports.iter().find(|s| s.local == local) {
                    if prev.name == name {
                        continue;
                    }
                    return Err(Diag::new(name_pos, format!("`{local}` is already imported as source `{}`", prev.name)).help("give one of them another name with `as`"));
                }
                if !self.script.sources.contains(&name) {
                    self.script.sources.push(name.clone());
                }
                self.script.source_imports.push(SourceImport { name, local, pos: name_pos });
            }
            self.removed.push(span);
            return Ok(next);
        }
        if !is_component_spec(&spec) {
            return Ok(next);
        }
        let Some((name, name_pos)) = default else {
            if !spec.ends_with(".perk") {
                // A named import of a script module, e.g. `./util.js`.
                return Ok(next);
            }
            return Err(Diag::new(pos, "a component import names one component").help("write `import Header from \"$lib/Header.perk\"`"));
        };
        if has_braces || namespace.is_some() {
            return Err(Diag::new(pos, "a component import names one component").help("write `import Header from \"$lib/Header.perk\"`"));
        }
        if !is_component_name(&name) {
            return Err(Diag::new(name_pos, format!("`{name}` cannot be a component tag")).help("the name starts with an uppercase letter and is used as `<Name>`"));
        }
        if !(spec.starts_with("$lib/") || spec.starts_with("./") || spec.starts_with("../")) || !spec.ends_with(".perk") {
            return Err(Diag::new(self.at(i), format!("`{spec}` is not a component path")).help("use `$lib/Header.perk` for a file in `src/lib`, or a relative path ending in `.perk`"));
        }
        if self.script.components.iter().any(|c| c.name == name) {
            return Err(Diag::new(pos, format!("`{name}` is already imported")));
        }
        self.script.components.push(ComponentImport { name, spec, pos });
        self.removed.push(span);
        self.component_spans.push(span);
        Ok(next)
    }

    /// `let a = $state(x), b = $state(y);` starting at the keyword.
    fn state_decl(&mut self, start: usize) -> Result<usize, Diag> {
        let kw = self.text(start);
        if kw != "let" {
            return Err(Diag::new(self.at(start), format!("`$state` is declared with `let`, not `{kw}`")).help("state changes when the page assigns to it, so write `let name = $state(value);`"));
        }
        let mut i = start + 1;
        loop {
            if !self.is_state_declarator(i) {
                return Err(Diag::new(self.at(i), "declare `$state` variables in a `let` of their own").help(STATE_HELP));
            }
            let name = self.text(i).to_owned();
            if !is_ident(&name) {
                return Err(Diag::new(self.at(i), format!("`{name}` cannot be a variable name")));
            }
            if self.script.state.iter().any(|(n, _)| *n == name) {
                return Err(Diag::new(self.at(i), format!("`$state` `{name}` is declared twice")));
            }
            let open = i + 3;
            let d = self.toks[open].depth;
            let close = (open + 1..self.toks.len()).find(|&k| self.toks[k].depth == d).expect("brackets balance in strict mode");
            let value = self.literal(open, close)?;
            self.script.state.push((name, value));
            i = close + 1;
            if self.punct(i, ",") {
                i += 1;
                continue;
            }
            if self.tok(i).is_some_and(|t| !t.nl_before && t.kind != Kind::Ident && !t.punct(self.src, ";")) {
                return Err(Diag::new(self.at(i), "expected `$state(…)` to be the whole initialiser").help(STATE_HELP));
            }
            let (next, end) = self.end_statement(close, "the declaration")?;
            self.removed.push((self.toks[start].start, end));
            return Ok(next);
        }
    }

    /// The initial value between `$state(` at `open` and `)` at `close`.
    fn literal(&self, open: usize, close: usize) -> Result<Expr, Diag> {
        let args = &self.toks[open + 1..close];
        if args.is_empty() {
            return Ok(Expr::Null);
        }
        let d = args[0].depth;
        if let Some(comma) = args.iter().find(|t| t.depth == d && t.punct(self.src, ",")) {
            return Err(Diag::new(self.base + comma.start, "`$state` takes one initial value"));
        }
        // Recognise only plain field paths here. Calls, computed names and
        // arbitrary JavaScript must never reach the Rust renderer.
        if args.len() >= 3 && args[0].kind == Kind::Ident && args[1].punct(self.src, ".") {
            let start = args[0].start;
            if let path @ Expr::Path { .. } = expr::parse(&self.src[start..args.last().unwrap().end], self.base + start)? {
                return Ok(path);
            }
        }
        self.parse_value(args)
    }

    /// A literal at `i` when the statement ends immediately after it.
    /// `None` when the initialiser is not a literal, which is ordinary page JavaScript.
    fn literal_at(&self, i: usize) -> Option<Expr> {
        let t = self.tok(i)?;
        if t.depth != 0 {
            return None;
        }
        if t.punct(self.src, "[") || t.punct(self.src, "{") {
            let close = if t.punct(self.src, "[") { "]" } else { "}" };
            let mut j = i + 1;
            while let Some(n) = self.tok(j) {
                if n.depth == 0 && n.punct(self.src, close) {
                    return self.ends_statement(j + 1).then(|| self.parse_value(&self.toks[i..=j]).ok()).flatten();
                }
                j += 1;
            }
            return None;
        }
        self.ends_statement(i + 1).then(|| self.parse_value(&self.toks[i..i + 1]).ok()).flatten()
    }

    fn ends_statement(&self, i: usize) -> bool {
        match self.tok(i) {
            None => true,
            Some(t) if t.punct(self.src, ";") => true,
            Some(t) if t.nl_before && t.depth == 0 => true,
            _ => false,
        }
    }

    fn parse_value(&self, toks: &[Tok]) -> Result<Expr, Diag> {
        let Some(first) = toks.first() else { return Ok(Expr::Null) };
        let pos = self.base + first.start;
        if first.punct(self.src, "[") || first.punct(self.src, "{") {
            let array = first.punct(self.src, "[");
            let close = if array { "]" } else { "}" };
            if toks.last().is_none_or(|t| !t.punct(self.src, close)) {
                return Err(Diag::new(pos, format!("unclosed `{}` in `$state`", if array { "[" } else { "{" })));
            }
            let inner = &toks[1..toks.len() - 1];
            let parts = split_commas(inner, first.depth + 1, self.src);
            if array {
                let mut xs = Vec::new();
                for part in parts {
                    if part.is_empty() {
                        continue;
                    }
                    xs.push(self.parse_value(part)?);
                }
                return Ok(Expr::List(xs));
            }
            let mut fields = Vec::new();
            for part in parts {
                if part.is_empty() {
                    continue;
                }
                let Some(colon) = part.iter().position(|t| t.depth == first.depth + 1 && t.punct(self.src, ":")) else {
                    return Err(Diag::new(self.base + part[0].start, "an object in `$state` is written `name: value`").help("shorthand and methods are not initial state"));
                };
                let key = match &part[..colon] {
                    [t] if t.kind == Kind::Ident => t.text(self.src).to_owned(),
                    [t] if t.kind == Kind::Str => unquote(t.text(self.src)),
                    _ => return Err(Diag::new(self.base + part[0].start, "an object key in `$state` is a name or a string")),
                };
                fields.push((key, self.parse_value(&part[colon + 1..])?));
            }
            return Ok(Expr::Obj(fields));
        }
        let text = |t: &Tok| t.text(self.src);
        match toks {
            [t] if t.kind == Kind::Str => return expr::parse(text(t), self.base + t.start),
            [t] if t.kind == Kind::Num => return number(text(t)).map(Expr::Num).ok_or_else(|| Diag::new(pos, format!("invalid number `{}`", text(t)))),
            [m, t] if m.punct(self.src, "-") && t.kind == Kind::Num => return number(text(t)).map(|n| Expr::Num(-n)).ok_or_else(|| Diag::new(self.base + t.start, format!("invalid number `{}`", text(t)))),
            [t] if t.ident(self.src, "true") => return Ok(Expr::Bool(true)),
            [t] if t.ident(self.src, "false") => return Ok(Expr::Bool(false)),
            [t] if t.ident(self.src, "null") => return Ok(Expr::Null),
            [t] if t.kind == Kind::Template && text(t).ends_with('`') => {
                return Err(Diag::new(pos, "initial state cannot be a template literal").help("use a quoted string, `$state(\"text\")`"));
            }
            _ => {}
        }
        Err(Diag::new(pos, "initial state must be a literal string, number, boolean, null, array or object").help("the server renders the page with this initial value, so it must mean the same thing in Rust and JavaScript"))
    }
}

fn split_commas<'a>(toks: &'a [Tok], depth: usize, src: &str) -> Vec<&'a [Tok]> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, t) in toks.iter().enumerate() {
        if t.depth == depth && t.punct(src, ",") {
            out.push(&toks[start..i]);
            start = i + 1;
        }
    }
    out.push(&toks[start..]);
    out
}

fn number(s: &str) -> Option<f64> {
    let s = s.replace('_', "");
    let radix = |p: &str, r: u32| s.strip_prefix(p).and_then(|d| u64::from_str_radix(d, r).ok()).map(|n| n as f64);
    radix("0x", 16).or_else(|| radix("0X", 16)).or_else(|| radix("0b", 2)).or_else(|| radix("0B", 2)).or_else(|| radix("0o", 8)).or_else(|| radix("0O", 8)).or_else(|| s.parse().ok())
}

fn unquote(s: &str) -> String {
    s.get(1..s.len().saturating_sub(1)).unwrap_or("").to_owned()
}

fn is_ident(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && ident_start(b[0]) && b[0] != b'#' && b.iter().all(|c| ident_byte(*c))
}

fn is_component_spec(spec: &str) -> bool {
    spec.starts_with("$lib/") || spec.starts_with("./") || spec.starts_with("../") || spec.ends_with(".perk")
}

fn is_component_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase()) && chars.all(|c| c.is_ascii_alphanumeric())
}

/// Removes byte ranges from `src`. A range that is alone on its lines takes
/// its indentation and line break with it.
fn cut(src: &str, spans: &[(usize, usize)]) -> String {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut last = 0;
    for &(mut s, mut e) in spans {
        let mut ls = s;
        while ls > last && matches!(b[ls - 1], b' ' | b'\t') {
            ls -= 1;
        }
        let mut le = e;
        while le < b.len() && matches!(b[le], b' ' | b'\t' | b'\r') {
            le += 1;
        }
        let line_start = ls == 0 || b[ls - 1] == b'\n';
        let line_end = le == b.len() || b[le] == b'\n';
        if line_start && line_end {
            s = ls;
            e = (le + 1).min(b.len());
        } else if line_start {
            e = le;
        }
        out.push_str(&src[last..s]);
        last = e;
    }
    out.push_str(&src[last..]);
    out
}

// ---------------------------------------------------------- identifier uses

pub fn idents(js: &str) -> Vec<crate::javascript::IdentUse> {
    crate::javascript::references(js, None)
}

/// Rewrites reads and writes of state variables `x` to `$s.x`, so assignments
/// reach the reactive store.
pub fn rewrite_state(js: &str, state: &[String]) -> String {
    let mut out = String::with_capacity(js.len() + 16);
    let mut last = 0;
    for u in idents(js) {
        if !state.contains(&u.name) {
            continue;
        }
        out.push_str(&js[last..u.start]);
        if u.shorthand {
            out.push_str(&format!("{}: $s.{}", u.name, u.name));
        } else {
            out.push_str("$s.");
            out.push_str(&u.name);
        }
        last = u.end;
    }
    out.push_str(&js[last..]);
    out
}

/// Replaces a free identifier. Property names and object keys stay.
pub fn rename_free(js: &str, from: &str, to: &str) -> String {
    rename(js, from, to, None)
}

pub fn rename_binding(js: &str, from: &str, to: &str) -> String {
    rename(js, from, to, Some(from))
}

fn rename(js: &str, from: &str, to: &str, binding: Option<&str>) -> String {
    let mut out = String::with_capacity(js.len());
    let mut last = 0;
    for u in crate::javascript::references(js, binding) {
        if u.name != from {
            continue;
        }
        out.push_str(&js[last..u.start]);
        if u.shorthand {
            out.push_str(&format!("{}: {to}", u.name));
        } else {
            out.push_str(to);
        }
        last = u.end;
    }
    out.push_str(&js[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_state_but_not_properties_or_strings() {
        let s = vec!["editing".to_owned(), "n".to_owned()];
        assert_eq!(rewrite_state("() => editing = !editing", &s), "() => $s.editing = !$s.editing");
        assert_eq!(rewrite_state("x.editing + 'editing' + `${n}`", &s), "x.editing + 'editing' + `${$s.n}`");
        assert_eq!(rewrite_state("f({ editing, n: 1 })", &s), "f({ editing: $s.editing, n: 1 })");
        assert_eq!(rewrite_state("const re = /editing/g; n / 2 / n", &s), "const re = /editing/g; $s.n / 2 / $s.n");
        assert_eq!(rewrite_state("`a ${ `b ${n}` } ${ {n}.n }`", &s), "`a ${ `b ${$s.n}` } ${ {n: $s.n}.n }`");
    }

    #[test]
    fn finds_field_reads() {
        let u = idents("() => save(data.displayName)");
        let d = u.iter().find(|u| u.name == "data").unwrap();
        assert_eq!(d.field.as_deref(), Some("displayName"));
    }

    #[test]
    fn tokenizes_numbers_and_regex_flags() {
        let src = "1e-3 + 0x1F / x / 2; return /a[/]b/gi";
        let toks = tokenize(src, true).unwrap();
        let kinds: Vec<(Kind, &str)> = toks.iter().map(|t| (t.kind, t.text(src))).collect();
        assert!(kinds.contains(&(Kind::Num, "1e-3")));
        assert!(kinds.contains(&(Kind::Num, "0x1F")));
        assert!(kinds.contains(&(Kind::Regex, "/a[/]b/gi")));
        assert_eq!(kinds.iter().filter(|(k, t)| *k == Kind::Punct && *t == "/").count(), 2);
    }
}
