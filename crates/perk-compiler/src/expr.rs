//! The initial-template expression language.
//!
//! Every expression here has defined behaviour in both targets: field reads,
//! arithmetic, ternaries, optional paths, nullish fallback, `!`, `&&`, `||`, strict equality and relational
//! comparison, portable Math helpers, and array membership. Other calls are rejected with a diagnostic that points the author at a
//! derived field on the resolver. Event handlers are not parsed here; they are
//! arbitrary JavaScript and only ever run in the browser.

use crate::Diag;

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// `root.seg.seg`; `pos` is the byte offset of `root` in the page file.
    Path { root: String, segs: Vec<String>, pos: usize },
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
    /// A literal array. Used as initial `$state`, not as a template expression.
    List(Vec<Expr>),
    /// A literal object. Used as initial `$state`.
    Obj(Vec<(String, Expr)>),
    Not(Box<Expr>),
    Math(MathFn, Box<Expr>),
    Optional(Box<Expr>),
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MathFn { Abs, Floor, Ceil, Round, Trunc }

impl MathFn {
    pub fn name(self) -> &'static str {
        match self {
            Self::Abs => "abs",
            Self::Floor => "floor",
            Self::Ceil => "ceil",
            Self::Round => "round",
            Self::Trunc => "trunc",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Min,
    Max,
    Includes,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Coalesce,
    And,
    Or,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Expr {
    /// Every `root` this expression reads, with the first field segment if any.
    pub fn paths(&self, out: &mut Vec<(String, Option<String>)>) {
        match self {
            Expr::Path { root, segs, .. } => out.push((root.clone(), segs.first().cloned())),
            Expr::Math(_, e) | Expr::Optional(e) | Expr::Not(e) => e.paths(out),
            Expr::Cond(test, yes, no) => {
                test.paths(out);
                yes.paths(out);
                no.paths(out);
            }
            Expr::List(xs) => xs.iter().for_each(|e| e.paths(out)),
            Expr::Obj(fs) => fs.iter().for_each(|(_, e)| e.paths(out)),
            Expr::Bin(_, a, b) => {
                a.paths(out);
                b.paths(out);
            }
            _ => {}
        }
    }

    pub fn roots(&self) -> Vec<String> {
        let mut v = Vec::new();
        self.paths(&mut v);
        v.into_iter().map(|(r, _)| r).collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String, usize),
    Str(String),
    Num(f64),
    Punct(&'static str, usize),
}

fn tokenize(src: &str, base: usize) -> Result<Vec<Tok>, Diag> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') {
                i += 1;
            }
            out.push(Tok::Ident(src[s..i].to_owned(), base + s));
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let s = i;
            while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
            if b.get(i) == Some(&b'.') {
                i += 1;
                while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
            }
            if matches!(b.get(i), Some(b'e' | b'E')) {
                i += 1;
                if matches!(b.get(i), Some(b'+' | b'-')) { i += 1; }
                while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
            }
            let n = src[s..i].parse::<f64>().ok().filter(|n| n.is_finite())
                .ok_or_else(|| Diag::new(base + s, format!("invalid number `{}`", &src[s..i])))?;
            out.push(Tok::Num(n));
        } else if c == b'"' || c == b'\'' {
            let s = i;
            i += 1;
            let mut val = String::new();
            loop {
                match b.get(i) {
                    None => return Err(Diag::new(base + s, "unterminated string")),
                    Some(&q) if q == c => break,
                    Some(b'\\') => {
                        let esc = src[i + 1..].chars().next().ok_or_else(|| Diag::new(base + i, "bad escape"))?;
                        val.push(match esc {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                        i += 1 + esc.len_utf8();
                    }
                    Some(_) => {
                        let ch = src[i..].chars().next().unwrap();
                        val.push(ch);
                        i += ch.len_utf8();
                    }
                }
            }
            i += 1;
            out.push(Tok::Str(val));
        } else {
            const PUNCT: &[&str] = &["??", "?.", "?", ":", "++", "--", "+", "-", "*", "/", "%", "===", "!==", "==", "!=", "<=", ">=", "&&", "||", "<", ">", "!", ".", "(", ")", ",", "{", "}", "[", "]"];
            let rest = &src[i..];
            let Some(p) = PUNCT.iter().find(|p| rest.starts_with(**p)) else {
                let ch = rest.chars().next().unwrap();
                return Err(unsupported(base + i, &format!("`{ch}`")));
            };
            out.push(Tok::Punct(p, base + i));
            i += p.len();
        }
    }
    Ok(out)
}

fn unsupported(pos: usize, what: &str) -> Diag {
    Diag::new(pos, format!("{what} is not supported in a template expression"))
        .help("template expressions are rendered by Rust on the server and by JavaScript in the browser, so they are limited to field reads, `.length`, literals, arithmetic, `?.`, `??`, `?:`, `!`, `&&`, `||`, `===`, `!==`, `<`, `<=`, `>`, `>=`")
}

struct Parser {
    toks: Vec<Tok>,
    i: usize,
    end: usize,
}

/// Parses `src`, which starts at byte offset `base` in the page file.
pub fn parse(src: &str, base: usize) -> Result<Expr, Diag> {
    let toks = tokenize(src, base)?;
    if toks.is_empty() {
        return Err(Diag::new(base, "empty expression"));
    }
    let mut p = Parser { toks, i: 0, end: base + src.len() };
    let e = p.conditional()?;
    if p.i < p.toks.len() {
        return Err(Diag::new(p.pos(), "unexpected token in expression"));
    }
    Ok(e)
}

pub(crate) fn arguments(src: &str, base: usize) -> Result<Vec<(String, Expr)>, Diag> {
    record(src, base, false)
}

pub(crate) fn record(src: &str, base: usize, element: bool) -> Result<Vec<(String, Expr)>, Diag> {
    let mut p = Parser { toks: tokenize(src, base)?, i: 0, end: base + src.len() };
    match p.argument(0, element)? {
        Expr::Obj(fields) if p.i == p.toks.len() => Ok(fields),
        _ => Err(Diag::new(p.pos(), "expected an argument object")),
    }
}

impl Parser {
    // Containers are accepted only in an argument, leaving ordinary template
    // expressions and their diagnostics unchanged.
    fn argument(&mut self, depth: usize, element: bool) -> Result<Expr, Diag> {
        if depth > 32 {
            return Err(Diag::new(self.pos(), "argument nesting exceeds 32 levels"));
        }
        if self.eat("[") {
            let mut items = Vec::new();
            while !self.eat("]") {
                items.push(self.argument(depth + 1, false)?);
                if self.eat("]") { break; }
                if !self.eat(",") {
                    return Err(Diag::new(self.pos(), "expected a comma or closing bracket"));
                }
            }
            return Ok(Expr::List(items));
        }
        if self.eat("{") {
            let mut fields = Vec::new();
            while !self.eat("}") {
                let (name, pos, quoted) = match self.toks.get(self.i).cloned() {
                    Some(Tok::Ident(name, pos)) => (name, pos, false),
                    Some(Tok::Str(name)) if element => (name, self.pos(), true),
                    _ => return Err(Diag::new(self.pos(), "expected an argument name")),
                };
                self.i += 1;
                let data_attr = quoted && (name.starts_with("aria-") || name.starts_with("data-"))
                    && !name.starts_with("data-perk") && name.len() > 5
                    && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
                if (!data_attr && !crate::parse::is_ident(&name)) || name.starts_with("__") {
                    return Err(Diag::new(pos, format!("`{name}` is not an argument name")));
                }
                if fields.iter().any(|(n, _)| n == &name) {
                    return Err(Diag::new(pos, format!("argument `{name}` is given twice")));
                }
                let value = if self.eat(":") {
                    self.argument(depth + 1, false)?
                } else if quoted {
                    return Err(Diag::new(pos, "a quoted spread key needs a value"));
                } else {
                    Expr::Path { root: name.clone(), segs: vec![], pos }
                };
                fields.push((name, value));
                if self.eat("}") { break; }
                if !self.eat(",") {
                    return Err(Diag::new(self.pos(), "expected a comma or closing brace"));
                }
            }
            return Ok(Expr::Obj(fields));
        }
        self.conditional()
    }

    fn pos(&self) -> usize {
        match self.toks.get(self.i) {
            Some(Tok::Ident(_, p) | Tok::Punct(_, p)) => *p,
            _ => self.end,
        }
    }

    fn eat(&mut self, punct: &str) -> bool {
        if matches!(self.toks.get(self.i), Some(Tok::Punct(p, _)) if *p == punct) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn conditional(&mut self) -> Result<Expr, Diag> {
        let mut e = self.eq()?;
        if self.eat("??") {
            loop {
                e = Expr::Bin(Op::Coalesce, Box::new(e), Box::new(self.eq()?));
                if !self.eat("??") { break; }
            }
            if self.eat("&&") || self.eat("||") {
                return Err(Diag::new(self.pos(), "use parentheses when combining `??` with logical operators"));
            }
        } else {
            e = self.and_tail(e)?;
            while self.eat("||") {
                let rhs = self.eq()?;
                e = Expr::Bin(Op::Or, Box::new(e), Box::new(self.and_tail(rhs)?));
            }
            if self.eat("??") {
                return Err(Diag::new(self.pos(), "use parentheses when combining `??` with logical operators"));
            }
        }
        if self.eat("?") {
            let yes = self.conditional()?;
            if !self.eat(":") {
                return Err(Diag::new(self.pos(), "expected `:` in conditional expression"));
            }
            let no = self.conditional()?;
            e = Expr::Cond(Box::new(e), Box::new(yes), Box::new(no));
        }
        Ok(e)
    }

    fn and_tail(&mut self, mut e: Expr) -> Result<Expr, Diag> {
        while self.eat("&&") {
            e = Expr::Bin(Op::And, Box::new(e), Box::new(self.eq()?));
        }
        Ok(e)
    }

    fn eq(&mut self) -> Result<Expr, Diag> {
        let mut e = self.rel()?;
        loop {
            let pos = self.pos();
            let op = if self.eat("===") {
                Op::Eq
            } else if self.eat("!==") {
                Op::Ne
            } else if self.eat("==") || self.eat("!=") {
                return Err(Diag::new(pos, "loose equality is not supported").help("use `===` or `!==`"));
            } else {
                return Ok(e);
            };
            e = Expr::Bin(op, Box::new(e), Box::new(self.rel()?));
        }
    }

    fn rel(&mut self) -> Result<Expr, Diag> {
        let mut e = self.sum()?;
        loop {
            let op = if self.eat("<=") {
                Op::Le
            } else if self.eat(">=") {
                Op::Ge
            } else if self.eat("<") {
                Op::Lt
            } else if self.eat(">") {
                Op::Gt
            } else {
                return Ok(e);
            };
            e = Expr::Bin(op, Box::new(e), Box::new(self.sum()?));
        }
    }

    fn sum(&mut self) -> Result<Expr, Diag> {
        let mut e = self.product()?;
        loop {
            let op = if self.eat("+") { Op::Add } else if self.eat("-") { Op::Sub } else { return Ok(e) };
            e = Expr::Bin(op, Box::new(e), Box::new(self.product()?));
        }
    }

    fn product(&mut self) -> Result<Expr, Diag> {
        let mut e = self.unary()?;
        loop {
            let op = if self.eat("*") { Op::Mul } else if self.eat("/") { Op::Div } else if self.eat("%") { Op::Rem } else { return Ok(e) };
            e = Expr::Bin(op, Box::new(e), Box::new(self.unary()?));
        }
    }

    fn unary(&mut self) -> Result<Expr, Diag> {
        if self.eat("!") {
            return Ok(Expr::Not(Box::new(self.unary()?)));
        }
        if self.eat("-") {
            return Ok(Expr::Bin(Op::Mul, Box::new(Expr::Num(-1.0)), Box::new(self.unary()?)));
        }
        if self.eat("+") {
            return Ok(Expr::Bin(Op::Mul, Box::new(Expr::Num(1.0)), Box::new(self.unary()?)));
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Expr, Diag> {
        let pos = self.pos();
        let tok = self.toks.get(self.i).cloned();
        self.i += 1;
        match tok {
            Some(Tok::Str(s)) => Ok(Expr::Str(s)),
            Some(Tok::Num(n)) => Ok(Expr::Num(n)),
            Some(Tok::Punct("(", _)) => {
                let e = self.conditional()?;
                if !self.eat(")") {
                    return Err(Diag::new(self.pos(), "expected `)`"));
                }
                Ok(e)
            }
            Some(Tok::Ident(name, p)) => match name.as_str() {
                "true" => Ok(Expr::Bool(true)),
                "false" => Ok(Expr::Bool(false)),
                "null" | "undefined" => Ok(Expr::Null),
                _ => {
                    let mut segs = Vec::new();
                    let mut optional = false;
                    loop {
                        if self.eat("?.") {
                            optional = true;
                        } else if !self.eat(".") {
                            break;
                        }
                        match self.toks.get(self.i).cloned() {
                            Some(Tok::Ident(s, _)) => {
                                segs.push(s);
                                self.i += 1;
                            }
                            _ => return Err(Diag::new(self.pos(), "expected a field name after `.`")),
                        }
                    }
                    if matches!(self.toks.get(self.i), Some(Tok::Punct("(", _))) {
                        // Treat the small allow-list as operators, so scope,
                        // substitution and field projection visit the operands only.
                        if !optional && segs.len() == 1 {
                            let method = segs[0].as_str();
                            if name == "Math" {
                                use MathFn::*;
                                if let Some(op) = [Abs, Floor, Ceil, Round, Trunc].into_iter().find(|op| op.name() == method) {
                                    self.i += 1;
                                    let arity = || Diag::new(p, format!("Math.{method} expects one argument"));
                                    if self.eat(")") { return Err(arity()); }
                                    let arg = self.conditional()?;
                                    if !self.eat(")") { return Err(arity()); }
                                    return Ok(Expr::Math(op, Box::new(arg)));
                                }
                            }
                            if name == "Math" && matches!(method, "min" | "max") {
                                self.i += 1;
                                let a = self.conditional()?;
                                if !self.eat(",") {
                                    return Err(Diag::new(p, format!("Math.{method} expects two arguments")));
                                }
                                let b = self.conditional()?;
                                if !self.eat(")") {
                                    return Err(Diag::new(p, format!("Math.{method} expects two arguments")));
                                }
                                let op = if method == "min" { Op::Min } else { Op::Max };
                                return Ok(Expr::Bin(op, Box::new(a), Box::new(b)));
                            }
                            if method == "includes" {
                                self.i += 1;
                                let needle = self.conditional()?;
                                if !self.eat(")") {
                                    return Err(Diag::new(p, "includes expects one argument"));
                                }
                                let list = Expr::Path { root: name, segs: vec![], pos: p };
                                return Ok(Expr::Bin(Op::Includes, Box::new(list), Box::new(needle)));
                            }
                        }
                        let callee = std::iter::once(name.as_str())
                            .chain(segs.iter().map(String::as_str))
                            .collect::<Vec<_>>()
                            .join(".");
                        return Err(Diag::new(
                            p,
                            format!("`{callee}(…)` cannot be rendered by the Rust server renderer"),
                        )
                        .help("Rust has to produce exactly the same text as the browser. Compute this value in the source's resolver and expose it as a field on the view (for example `data.formattedDate`), then read that field here"));
                    }
                    let path = Expr::Path { root: name, segs, pos: p };
                    Ok(if optional { Expr::Optional(Box::new(path)) } else { path })
                }
            },
            _ => Err(unsupported(pos, "this token")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_paths_and_operators() {
        let e = parse("!editing && data.items.length > 0", 0).unwrap();
        assert!(matches!(e, Expr::Bin(Op::And, _, _)));
    }

    #[test]
    fn conditional_and_numeric_precedence() {
        assert!(matches!(parse("!a + b", 0).unwrap(), Expr::Bin(Op::Add, lhs, _) if matches!(*lhs, Expr::Not(_))));
        let e = parse("a?.field ?? b ? a + b * c : d ? x : y", 0).unwrap();
        let Expr::Cond(test, yes, no) = e else { panic!() };
        assert!(matches!(*test, Expr::Bin(Op::Coalesce, _, _)));
        assert!(matches!(*yes, Expr::Bin(Op::Add, _, rhs) if matches!(*rhs, Expr::Bin(Op::Mul, _, _))));
        assert!(matches!(*no, Expr::Cond(..)));
        for bad in ["a ?? b || c", "a && b ?? c", "a?.()", "a ? b", "++count", "count--", "count = 2"] {
            assert!(parse(bad, 0).is_err(), "{bad}");
        }
        assert!(parse("(a && b) ?? c", 0).is_ok());
    }

    #[test]
    fn optional_fields_and_branches_keep_projection_boundaries() {
        let opts = crate::Options { state_type: "crate::AppState", sources_module: "crate::sources" };
        let src = r#"<script>import { invoice } from "$sources";</script>
<DataSource source={invoice} load="server" let:data>
<p>{data.price * data.quantity}</p>
</DataSource>"#;
        let page = crate::compile_page(src, &opts).unwrap_or_else(|d| panic!("{}", d.msg));
        assert!(page.js.is_none());
        assert!(!page.rust.contains("BROWSER_invoice"));
        let src = src.replace("</script>", "let open = $state(false);</script>")
            .replace("</DataSource>", "<p>{open ? data.author?.name ?? 'missing' : data.label}</p></DataSource>");
        let page = crate::compile_page(&src, &opts).unwrap_or_else(|d| panic!("{}", d.msg));
        let shape = page.rust.lines().find(|l| l.starts_with("static BROWSER_invoice")).unwrap();
        assert!(shape.contains("author") && shape.contains("name") && shape.contains("label"));
        assert!(!shape.contains("price") && !shape.contains("quantity"));
        assert!(page.rust.contains("perk_optional()"));
        assert!(page.js.unwrap().contains("data?.author?.name"));
    }

    #[test]
    fn rejects_calls_with_help() {
        let d = parse("format(data.joined)", 10).unwrap_err();
        assert_eq!(d.pos, 10);
        assert!(d.msg.contains("`format(…)`"));
        assert!(d.help.unwrap().contains("resolver"));
        assert!(parse("data.name.toUpperCase()", 0).unwrap_err().msg.contains("toUpperCase"));
    }
}
