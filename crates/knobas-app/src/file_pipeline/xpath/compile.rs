//! XPath 1.0 read into a tree, as the query field reads it (`compile` in
//! `app/src/lib/render/xml-xpath.ts`), with its words for where an
//! expression breaks. A place is a character of the expression, from 0.

/// Where an expression breaks or stops, in words, and the character it
/// breaks at (from 0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct XPathError {
    pub(super) message: String,
    pub(super) at: usize,
    /// The query looked at more of the document than one query may.
    pub(super) budget: bool,
}

impl XPathError {
    pub(super) fn new(message: impl Into<String>, at: usize) -> Self {
        Self {
            message: message.into(),
            at,
            budget: false,
        }
    }
}

/// How deep an expression may nest: past it, it is refused before it is
/// read further, so no expression can take the worker's stack.
const DEEPEST: usize = 64;

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Lit(String),
    Num(f64),
    Op(&'static str),
    Name(Option<String>, String),
    Fn(String),
    Type(String),
    Axis(Axis),
    /// `//`, `::`, `..`, `(`, `)`, `[`, `]`, `@`, `,`, `.`, `/`.
    P(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Axis {
    Ancestor,
    AncestorOrSelf,
    Attribute,
    Child,
    Descendant,
    DescendantOrSelf,
    Following,
    FollowingSibling,
    Namespace,
    Parent,
    Preceding,
    PrecedingSibling,
    Itself,
}

impl Axis {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "ancestor" => Self::Ancestor,
            "ancestor-or-self" => Self::AncestorOrSelf,
            "attribute" => Self::Attribute,
            "child" => Self::Child,
            "descendant" => Self::Descendant,
            "descendant-or-self" => Self::DescendantOrSelf,
            "following" => Self::Following,
            "following-sibling" => Self::FollowingSibling,
            "namespace" => Self::Namespace,
            "parent" => Self::Parent,
            "preceding" => Self::Preceding,
            "preceding-sibling" => Self::PrecedingSibling,
            "self" => Self::Itself,
            _ => return None,
        })
    }
    /// An axis read nearest first.
    pub(super) fn reverse(self) -> bool {
        matches!(
            self,
            Self::Ancestor | Self::AncestorOrSelf | Self::Preceding | Self::PrecedingSibling
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Test {
    Node,
    Text,
    Comment,
    Any,
    Pi(Option<String>),
    NsAny {
        prefix: String,
        at: usize,
    },
    Name {
        prefix: Option<String>,
        local: String,
        at: usize,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Step {
    pub(super) axis: Axis,
    pub(super) test: Test,
    pub(super) preds: Vec<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Expr {
    Num(f64),
    Lit(String),
    Or(Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Cmp(&'static str, Box<Expr>, Box<Expr>),
    Arith(&'static str, Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
    Union(Box<Expr>, Box<Expr>),
    Filter(Box<Expr>, Vec<Expr>),
    Path {
        abs: bool,
        base: Option<Box<Expr>>,
        steps: Vec<Step>,
    },
    Fn {
        name: String,
        args: Vec<Expr>,
        at: usize,
    },
}

fn name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c >= '\u{C0}'
}

fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '\u{B7}') || c >= '\u{C0}'
}

/// The name at `i`, where one starts there.
fn name_at(src: &[char], i: usize) -> Option<String> {
    if !src.get(i).is_some_and(|c| name_start(*c)) {
        return None;
    }
    let mut j = i + 1;
    while src.get(j).is_some_and(|c| name_char(*c)) {
        j += 1;
    }
    Some(src[i..j].iter().collect())
}

/// `s` as JavaScript's `JSON.stringify` writes it, as the field's words quote it.
pub(super) fn quoted(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

const NODE_TYPES: [&str; 4] = ["comment", "text", "processing-instruction", "node"];

fn lex(src: &[char]) -> Result<Vec<(Tok, usize)>, XPathError> {
    let mut out: Vec<(Tok, usize)> = Vec::new();
    let n = src.len();
    let mut i = 0;
    // XPath 1.0, 3.7: after anything but `@`, `::`, `(`, `[`, `,`, an operator or a `/`, `*` multiplies and a name is an operator.
    let operand = |out: &[(Tok, usize)]| match out.last() {
        None => false,
        Some((Tok::Op(_), _)) => false,
        Some((Tok::P(p), _)) => !matches!(*p, "@" | "::" | "(" | "[" | "," | "/" | "//"),
        Some(_) => true,
    };
    while i < n {
        let ch = src[i];
        if matches!(ch, ' ' | '\n' | '\t' | '\r') {
            i += 1;
            continue;
        }
        let at = i;
        if ch == '"' || ch == '\'' {
            let Some(e) = src[i + 1..]
                .iter()
                .position(|c| *c == ch)
                .map(|e| e + i + 1)
            else {
                return Err(XPathError::new(
                    format!(
                        "The text that starts at character {} is not closed: a {ch} is missing.",
                        i + 1
                    ),
                    i,
                ));
            };
            out.push((Tok::Lit(src[i + 1..e].iter().collect()), at));
            i = e + 1;
            continue;
        }
        let digit = |k: usize| src.get(k).is_some_and(char::is_ascii_digit);
        if digit(i) || (ch == '.' && digit(i + 1)) {
            let mut j = i;
            while digit(j) {
                j += 1;
            }
            if src.get(j) == Some(&'.') {
                j += 1;
                while digit(j) {
                    j += 1;
                }
            }
            let text: String = src[i..j].iter().collect();
            out.push((Tok::Num(text.parse().unwrap_or(f64::NAN)), at));
            i = j;
            continue;
        }
        let next = src.get(i + 1).copied();
        let two = match (ch, next) {
            ('/', Some('/')) => Some(Tok::P("//")),
            (':', Some(':')) => Some(Tok::P("::")),
            ('.', Some('.')) => Some(Tok::P("..")),
            ('!', Some('=')) => Some(Tok::Op("!=")),
            ('<', Some('=')) => Some(Tok::Op("<=")),
            ('>', Some('=')) => Some(Tok::Op(">=")),
            _ => None,
        };
        if let Some(tok) = two {
            out.push((tok, at));
            i += 2;
            continue;
        }
        let one = match ch {
            '(' => Some(Tok::P("(")),
            ')' => Some(Tok::P(")")),
            '[' => Some(Tok::P("[")),
            ']' => Some(Tok::P("]")),
            '@' => Some(Tok::P("@")),
            ',' => Some(Tok::P(",")),
            '.' => Some(Tok::P(".")),
            '/' => Some(Tok::P("/")),
            '|' => Some(Tok::Op("|")),
            '+' => Some(Tok::Op("+")),
            '-' => Some(Tok::Op("-")),
            '=' => Some(Tok::Op("=")),
            '<' => Some(Tok::Op("<")),
            '>' => Some(Tok::Op(">")),
            _ => None,
        };
        if let Some(tok) = one {
            out.push((tok, at));
            i += 1;
            continue;
        }
        if ch == '*' {
            let tok = if operand(&out) {
                Tok::Op("*")
            } else {
                Tok::Name(None, "*".to_owned())
            };
            out.push((tok, at));
            i += 1;
            continue;
        }
        if ch == '$' {
            let named =
                name_at(src, i + 1).map_or_else(|| "a variable".to_owned(), |m| format!("${m}"));
            return Err(XPathError::new(
                format!("knobas has no value for {named}: a query stands by itself."),
                i,
            ));
        }
        let Some(mut name) = name_at(src, i) else {
            return Err(XPathError::new(
                format!(
                    "{} at character {} is not part of XPath.",
                    quoted(&ch.to_string()),
                    i + 1
                ),
                i,
            ));
        };
        i += name.chars().count();
        if operand(&out) {
            let op = match name.as_str() {
                "and" => Some("and"),
                "or" => Some("or"),
                "mod" => Some("mod"),
                "div" => Some("div"),
                _ => None,
            };
            if let Some(op) = op {
                out.push((Tok::Op(op), at));
                continue;
            }
        }
        let mut prefix = None;
        if src.get(i) == Some(&':') && src.get(i + 1) != Some(&':') {
            if src.get(i + 1) == Some(&'*') {
                out.push((Tok::Name(Some(name), "*".to_owned()), at));
                i += 2;
                continue;
            }
            let Some(local) = name_at(src, i + 1) else {
                return Err(XPathError::new(
                    format!("A name is missing after {name}: at character {}.", i + 2),
                    i,
                ));
            };
            i += 1 + local.chars().count();
            prefix = Some(std::mem::replace(&mut name, local));
        }
        let mut j = i;
        while matches!(src.get(j), Some(' ' | '\n' | '\t')) {
            j += 1;
        }
        if src.get(j) == Some(&'(') && prefix.is_none() {
            let tok = if NODE_TYPES.contains(&name.as_str()) {
                Tok::Type(name)
            } else {
                Tok::Fn(name)
            };
            out.push((tok, at));
        } else if src.get(j) == Some(&':') && src.get(j + 1) == Some(&':') && prefix.is_none() {
            let Some(axis) = Axis::named(&name) else {
                return Err(XPathError::new(
                    format!(
                        "{name} is no axis. The axes are child, descendant, parent, ancestor, following-sibling, preceding-sibling, following, preceding, attribute and self."
                    ),
                    at,
                ));
            };
            out.push((Tok::Axis(axis), at));
        } else {
            out.push((Tok::Name(prefix, name), at));
        }
    }
    Ok(out)
}

/// A function's least and most arguments (99: any number).
fn arity(name: &str) -> Option<(usize, usize)> {
    Some(match name {
        "last" | "position" | "true" | "false" => (0, 0),
        "count" | "boolean" | "not" | "lang" | "sum" | "floor" | "ceiling" | "round" => (1, 1),
        "local-name" | "namespace-uri" | "name" | "string" | "string-length"
        | "normalize-space" | "number" => (0, 1),
        "concat" => (2, 99),
        "starts-with" | "contains" | "substring-before" | "substring-after" => (2, 2),
        "substring" => (2, 3),
        "translate" => (3, 3),
        _ => return None,
    })
}

/// What does it in XPath 1.0, for a function that came later.
fn later(name: &str) -> Option<&'static str> {
    Some(match name {
        "lower-case" => "translate(., 'ABC…', 'abc…')",
        "upper-case" => "translate(., 'abc…', 'ABC…')",
        "ends-with" => "substring(., string-length(.) - n)",
        "matches" => "contains() or starts-with()",
        "string-join" => "concat()",
        "replace" => "translate() or substring-before() and substring-after()",
        "format-number" => "round()",
        "exists" => "boolean()",
        "empty" => "not()",
        _ => return None,
    })
}

fn check_fn(name: &str, args: usize, at: usize) -> Result<(), XPathError> {
    let Some((least, most)) = arity(name) else {
        if name == "id" {
            return Err(XPathError::new(
                "id() needs a DTD, which knobas does not read.",
                at,
            ));
        }
        let hint = later(name).map_or_else(String::new, |l| {
            format!(" It came with XPath 2.0; here, {l} does it.")
        });
        return Err(XPathError::new(
            format!("XPath 1.0 has no {name}().{hint}"),
            at,
        ));
    };
    if args < least || args > most {
        let takes = if least == most {
            least.to_string()
        } else if most == 99 {
            format!("{least} to any number of")
        } else {
            format!("{least} to {most}")
        };
        let values = if least == 1 && most == 1 {
            "value"
        } else {
            "values"
        };
        return Err(XPathError::new(
            format!("{name}() takes {takes} {values}; it was given {args}."),
            at,
        ));
    }
    Ok(())
}

struct Parser<'a> {
    src: &'a [char],
    toks: Vec<(Tok, usize)>,
    p: usize,
    depth: usize,
}

const DOS: fn() -> Step = || Step {
    axis: Axis::DescendantOrSelf,
    test: Test::Node,
    preds: Vec::new(),
};

impl Parser<'_> {
    fn peek(&self) -> Option<&(Tok, usize)> {
        self.toks.get(self.p)
    }
    fn is(&self, tok: &Tok) -> bool {
        self.peek().is_some_and(|(t, _)| t == tok)
    }
    fn take(&mut self, tok: &Tok) -> Option<usize> {
        if self.is(tok) {
            self.p += 1;
            Some(self.toks[self.p - 1].1)
        } else {
            None
        }
    }
    fn end_at(&self) -> usize {
        self.src.len()
    }
    /// The twelve characters from `at`, quoted.
    fn shown(&self, at: usize) -> String {
        let to = (at + 12).min(self.src.len());
        quoted(&self.src[at..to].iter().collect::<String>())
    }
    fn need(&mut self, tok: &Tok, what: &str, opened: Option<usize>) -> Result<usize, XPathError> {
        if let Some(at) = self.take(tok) {
            return Ok(at);
        }
        let here = self.peek().map(|(_, at)| *at);
        let message = match (opened, here) {
            (Some(o), _) => format!(
                "{what} is missing: what opens at character {} is not closed.",
                o + 1
            ),
            (None, Some(h)) => format!("{what} is missing before character {}.", h + 1),
            (None, None) => format!("{what} is missing at the end."),
        };
        Err(XPathError::new(
            message,
            here.unwrap_or_else(|| self.end_at()),
        ))
    }
    fn deeper(&mut self) -> Result<(), XPathError> {
        self.depth += 1;
        if self.depth > DEEPEST {
            let at = self.peek().map_or_else(|| self.end_at(), |(_, at)| *at);
            return Err(XPathError::new(
                format!(
                    "The expression nests deeper than {DEEPEST} levels, more than knobas reads."
                ),
                at,
            ));
        }
        Ok(())
    }

    fn or(&mut self) -> Result<Expr, XPathError> {
        self.deeper()?;
        let e = self.binary(0);
        self.depth -= 1;
        e
    }

    /// The binary operators, loosest first: or, and, equality, relation,
    /// sum, product; then unary minus.
    fn binary(&mut self, level: usize) -> Result<Expr, XPathError> {
        const LEVELS: [&[&str]; 6] = [
            &["or"],
            &["and"],
            &["=", "!="],
            &["<", "<=", ">", ">="],
            &["+", "-"],
            &["*", "div", "mod"],
        ];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut a = self.binary(level + 1)?;
        loop {
            let op = match self.peek() {
                Some((Tok::Op(op), _)) if LEVELS[level].contains(op) => *op,
                _ => return Ok(a),
            };
            self.p += 1;
            if self.p >= self.toks.len() {
                return Err(XPathError::new(
                    format!("Something is missing after {op}."),
                    self.end_at(),
                ));
            }
            let b = Box::new(self.binary(level + 1)?);
            let a0 = Box::new(a);
            a = match level {
                0 => Expr::Or(a0, b),
                1 => Expr::And(a0, b),
                2 | 3 => Expr::Cmp(op, a0, b),
                _ => Expr::Arith(op, a0, b),
            };
        }
    }

    fn unary(&mut self) -> Result<Expr, XPathError> {
        let mut neg = false;
        while self.take(&Tok::Op("-")).is_some() {
            neg = !neg;
        }
        let a = self.union()?;
        Ok(if neg { Expr::Neg(Box::new(a)) } else { a })
    }

    fn union(&mut self) -> Result<Expr, XPathError> {
        let mut a = self.path()?;
        while self.take(&Tok::Op("|")).is_some() {
            a = Expr::Union(Box::new(a), Box::new(self.path()?));
        }
        Ok(a)
    }

    fn preds(&mut self) -> Result<Vec<Expr>, XPathError> {
        let mut out = Vec::new();
        while let Some(open) = self.take(&Tok::P("[")) {
            if self.is(&Tok::P("]")) {
                return Err(XPathError::new(
                    format!("The test that opens at character {} is empty.", open + 1),
                    open,
                ));
            }
            out.push(self.or()?);
            self.need(&Tok::P("]"), "A ]", Some(open))?;
        }
        Ok(out)
    }

    fn starts_step(&self) -> bool {
        matches!(
            self.peek(),
            Some((
                Tok::Name(..) | Tok::Axis(_) | Tok::Type(_) | Tok::P("@" | "." | ".."),
                _
            ))
        )
    }

    fn step(&mut self) -> Result<Step, XPathError> {
        let bare = |axis| Step {
            axis,
            test: Test::Node,
            preds: Vec::new(),
        };
        if self.take(&Tok::P(".")).is_some() {
            return Ok(bare(Axis::Itself));
        }
        if self.take(&Tok::P("..")).is_some() {
            return Ok(bare(Axis::Parent));
        }
        let mut axis = Axis::Child;
        let mut axis_at = 0;
        if let Some((Tok::Axis(a), at)) = self.peek().cloned() {
            self.p += 1;
            axis = a;
            axis_at = at;
            self.need(&Tok::P("::"), "::", None)?;
        } else if self.take(&Tok::P("@")).is_some() {
            axis = Axis::Attribute;
        }
        if axis == Axis::Namespace {
            return Err(XPathError::new(
                "knobas does not read the namespace axis.",
                axis_at,
            ));
        }
        let test = if let Some((Tok::Type(ty), at)) = self.peek().cloned() {
            self.p += 1;
            self.need(&Tok::P("("), "A (", None)?;
            let mut name = None;
            if ty == "processing-instruction"
                && let Some((Tok::Lit(l), _)) = self.peek().cloned()
            {
                self.p += 1;
                name = Some(l);
            }
            self.need(&Tok::P(")"), "A )", Some(at))?;
            match ty.as_str() {
                "node" => Test::Node,
                "text" => Test::Text,
                "comment" => Test::Comment,
                _ => Test::Pi(name),
            }
        } else if let Some((Tok::Name(prefix, local), at)) = self.peek().cloned() {
            self.p += 1;
            match (prefix, local.as_str()) {
                (None, "*") => Test::Any,
                (Some(prefix), "*") => Test::NsAny { prefix, at },
                (prefix, _) => Test::Name { prefix, local, at },
            }
        } else {
            let here = self.peek().map(|(_, at)| *at);
            return Err(XPathError::new(
                here.map_or_else(
                    || "A name is missing at the end.".to_owned(),
                    |h| format!("A name is missing at character {}.", h + 1),
                ),
                here.unwrap_or_else(|| self.end_at()),
            ));
        };
        Ok(Step {
            axis,
            test,
            preds: self.preds()?,
        })
    }

    fn steps(&mut self, mut out: Vec<Step>) -> Result<Vec<Step>, XPathError> {
        out.push(self.step()?);
        loop {
            if self.take(&Tok::P("/")).is_some() {
                out.push(self.step()?);
            } else if self.take(&Tok::P("//")).is_some() {
                out.push(DOS());
                out.push(self.step()?);
            } else {
                return Ok(out);
            }
        }
    }

    fn path(&mut self) -> Result<Expr, XPathError> {
        let rooted = |steps| Expr::Path {
            abs: true,
            base: None,
            steps,
        };
        if self.take(&Tok::P("/")).is_some() {
            let steps = if self.starts_step() {
                self.steps(Vec::new())?
            } else {
                Vec::new()
            };
            return Ok(rooted(steps));
        }
        if self.take(&Tok::P("//")).is_some() {
            return Ok(rooted(self.steps(vec![DOS()])?));
        }
        if self.starts_step() {
            return Ok(Expr::Path {
                abs: false,
                base: None,
                steps: self.steps(Vec::new())?,
            });
        }
        // A filter expression, perhaps with a path after it.
        let mut prim = match self.peek().cloned() {
            Some((Tok::P("("), open)) => {
                self.p += 1;
                let e = self.or()?;
                self.need(&Tok::P(")"), "A )", Some(open))?;
                e
            }
            Some((Tok::Lit(v), _)) => {
                self.p += 1;
                Expr::Lit(v)
            }
            Some((Tok::Num(v), _)) => {
                self.p += 1;
                Expr::Num(v)
            }
            Some((Tok::Fn(name), at)) => {
                self.p += 1;
                self.need(&Tok::P("("), "A (", None)?;
                let mut args = Vec::new();
                if !self.is(&Tok::P(")")) {
                    loop {
                        args.push(self.or()?);
                        if self.take(&Tok::P(",")).is_none() {
                            break;
                        }
                    }
                }
                self.need(&Tok::P(")"), "A )", Some(at))?;
                check_fn(&name, args.len(), at)?;
                Expr::Fn { name, args, at }
            }
            Some((_, at)) => {
                return Err(XPathError::new(
                    format!("{} cannot stand at character {}.", self.shown(at), at + 1),
                    at,
                ));
            }
            None => {
                return Err(XPathError::new(
                    "The expression stops where something should follow.",
                    self.end_at(),
                ));
            }
        };
        let preds = self.preds()?;
        if !preds.is_empty() {
            prim = Expr::Filter(Box::new(prim), preds);
        }
        if self.is(&Tok::P("/")) || self.is(&Tok::P("//")) {
            let mut out = Vec::new();
            if self.take(&Tok::P("//")).is_some() {
                out.push(DOS());
            } else {
                self.p += 1;
            }
            return Ok(Expr::Path {
                abs: false,
                base: Some(Box::new(prim)),
                steps: self.steps(out)?,
            });
        }
        Ok(prim)
    }
}

/// Reads `source`: what is wrong, in words, and where, where it does not read.
pub(super) fn compile(source: &str) -> Result<Expr, XPathError> {
    let src: Vec<char> = source.chars().collect();
    let toks = lex(&src)?;
    if toks.is_empty() {
        return Err(XPathError::new("Nothing to ask yet.", 0));
    }
    let mut parser = Parser {
        src: &src,
        toks,
        p: 0,
        depth: 0,
    };
    let ast = parser.or()?;
    if let Some((_, at)) = parser.peek() {
        let at = *at;
        return Err(XPathError::new(
            format!("{} cannot stand at character {}.", parser.shown(at), at + 1),
            at,
        ));
    }
    Ok(ast)
}
