//! XPath 1.0 answered over an outline, as the query field answers it (`run`
//! in `app/src/lib/render/xml-xpath.ts`): a name matches as the document
//! writes it (`NAME_AS_WRITTEN`), a prefix is the document's own, and the
//! query counts its looks against a budget. A node is a number: a row, or
//! `rows + its row` for an attribute.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use super::compile::{Axis, Expr, Step, Test, XPathError};
use super::outline::{CDATA, COMMENT, EL, NONE, Outline, PI, TEXT, XML_NS};

/// Björn's answer 4 (2026-11-23): a name in a query with no prefix matches
/// the element as the document writes it, not XPath 1.0's "in no
/// namespace". The field's `NAME_AS_WRITTEN`, which this follows.
pub(super) const NAME_AS_WRITTEN: bool = true;

/// What a query answers: nodes in document order, or a value.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    Nodes(Vec<u32>),
    Str(String),
    Num(f64),
    Bool(bool),
}

/// Why a query gave no answer.
#[derive(Debug)]
pub(super) enum Halt {
    /// Where it breaks, or that it looked at too much.
    Said(XPathError),
    /// The step's stop flag was set: its deadline passed.
    Stopped,
}

impl From<XPathError> for Halt {
    fn from(error: XPathError) -> Self {
        Self::Said(error)
    }
}

type Got<T> = Result<T, Halt>;

/// A number as XPath prints it, with fifteen digits as xmllint does:
/// `487382.14`, never an exponent.
pub(super) fn num_str(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_owned();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    let r: f64 = format!("{x:.14e}").parse().unwrap_or(x);
    if r.abs() < 1e-6 {
        // JavaScript writes these with an exponent, and the field then at
        // most twenty decimals.
        let s = format!("{r:.20}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        return if s == "-0" {
            "-0".to_owned()
        } else {
            s.to_owned()
        };
    }
    format!("{r}")
}

/// A string read as a number: XPath's form only, else NaN.
fn to_num(s: &str) -> f64 {
    let t = s.trim();
    let body = t.strip_prefix('-').unwrap_or(t);
    let (whole, frac) = body
        .split_once('.')
        .map_or((body, None), |(w, f)| (w, Some(f)));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let ok = match frac {
        None => !whole.is_empty() && digits(whole),
        Some(f) => digits(whole) && digits(f) && (!whole.is_empty() || !f.is_empty()),
    };
    if ok {
        t.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// JavaScript's `Math.round`: halves up, toward positive infinity.
fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// A node test made ready for one axis.
enum Tester {
    All,
    Text,
    Comment,
    Pi(Option<Option<u32>>),
    AnyAttr,
    AnyEl,
    NsAttr(Option<u32>),
    NsEl(Option<u32>),
    NamedAttr(Option<u32>, Option<u32>),
    NamedEl(Option<u32>, Option<u32>),
    AttrByName(Option<u32>),
    ElByName(Option<u32>),
    ElStrict(Option<u32>),
}

pub(super) struct Ctx {
    node: u32,
    pos: usize,
    size: usize,
}

pub(super) struct Run<'o, 't> {
    o: &'o Outline<'t>,
    n: u32,
    strict: bool,
    prefixes: Vec<(String, String)>,
    left: i64,
    ticks: u64,
    stop: &'o AtomicBool,
}

/// The message a query stopped at its budget says, as the field's.
pub(super) const OVER_BUDGET: &str =
    "Stopped: the query looked at more of the document than knobas lets one query look at.";

/// Answers `expr` on `o`, looking at no more than `budget` nodes, stopping
/// when `stop` is set.
pub(super) fn answer(o: &Outline<'_>, expr: &Expr, budget: i64, stop: &AtomicBool) -> Got<Value> {
    let mut run = Run {
        o,
        n: o.n(),
        strict: !NAME_AS_WRITTEN,
        prefixes: o.prefixes(),
        left: budget,
        ticks: 0,
        stop,
    };
    run.ev(
        expr,
        &Ctx {
            node: 0,
            pos: 1,
            size: 1,
        },
    )
}

impl Run<'_, '_> {
    fn spend(&mut self, k: u64) -> Got<()> {
        self.left -= i64::try_from(k).unwrap_or(i64::MAX);
        if self.left < 0 {
            return Err(Halt::Said(XPathError {
                message: OVER_BUDGET.to_owned(),
                at: 0,
                budget: true,
            }));
        }
        self.ticks += 1;
        if self.ticks.is_multiple_of(4096) && self.stop.load(Ordering::Relaxed) {
            return Err(Halt::Stopped);
        }
        Ok(())
    }

    fn name_id(&self, s: &str) -> Option<u32> {
        self.o
            .names
            .iter()
            .position(|n| n == s)
            .and_then(|i| u32::try_from(i).ok())
    }

    fn uri_id(&self, prefix: &str, at: usize) -> Got<Option<u32>> {
        let uri = if prefix == "xml" {
            XML_NS
        } else {
            match self.prefixes.iter().find(|(p, _)| p == prefix) {
                Some((_, uri)) => uri.as_str(),
                None => {
                    let bound: Vec<String> =
                        self.prefixes.iter().map(|(p, _)| format!("{p}:")).collect();
                    let bound = if bound.is_empty() {
                        "none".to_owned()
                    } else {
                        bound.join(", ")
                    };
                    return Err(Halt::Said(XPathError::new(
                        format!("The document binds no prefix {prefix}:. It binds {bound}."),
                        at,
                    )));
                }
            }
        };
        Ok(self
            .o
            .uris
            .iter()
            .position(|u| u == uri)
            .and_then(|i| u32::try_from(i).ok()))
    }

    fn is_ns_decl(&self, a: u32) -> bool {
        let name = &self.o.names[self.o.attrs[a as usize].name as usize];
        name == "xmlns" || name.starts_with("xmlns:")
    }

    /// Where a node stands in document order: an attribute just after its
    /// element, before the element's first child.
    fn key(&self, id: u32) -> f64 {
        if id < self.n {
            return f64::from(id);
        }
        let a = &self.o.attrs[(id - self.n) as usize];
        let owner = &self.o.rows[a.owner as usize];
        f64::from(a.owner) + f64::from(id - self.n - owner.a0 + 1) / f64::from(owner.an + 1)
    }

    fn tester(&self, test: &Test, axis: Axis) -> Got<Tester> {
        let on_attr = axis == Axis::Attribute;
        Ok(match test {
            Test::Node => Tester::All,
            Test::Text => Tester::Text,
            Test::Comment => Tester::Comment,
            Test::Pi(name) => Tester::Pi(name.as_ref().map(|n| self.name_id(n))),
            Test::Any if on_attr => Tester::AnyAttr,
            Test::Any => Tester::AnyEl,
            Test::NsAny { prefix, at } => {
                let u = self.uri_id(prefix, *at)?;
                if on_attr {
                    Tester::NsAttr(u)
                } else {
                    Tester::NsEl(u)
                }
            }
            Test::Name {
                prefix: Some(prefix),
                local,
                at,
            } => {
                let u = self.uri_id(prefix, *at)?;
                let local = self.name_id(local);
                if on_attr {
                    Tester::NamedAttr(local, u)
                } else {
                    Tester::NamedEl(local, u)
                }
            }
            Test::Name {
                prefix: None,
                local,
                ..
            } => {
                let local = self.name_id(local);
                if on_attr {
                    Tester::AttrByName(local)
                } else if self.strict {
                    Tester::ElStrict(local)
                } else {
                    Tester::ElByName(local)
                }
            }
        })
    }

    fn passes(&self, t: &Tester, id: u32) -> bool {
        let n = self.n;
        let row = || &self.o.rows[id as usize];
        let attr = || &self.o.attrs[(id - n) as usize];
        let el = || id < n && row().kind == EL;
        match t {
            Tester::All => true,
            Tester::Text => id < n && matches!(row().kind, TEXT | CDATA),
            Tester::Comment => id < n && row().kind == COMMENT,
            Tester::Pi(want) => {
                id < n && row().kind == PI && want.is_none_or(|w| w == Some(row().name))
            }
            Tester::AnyAttr => id >= n,
            Tester::AnyEl => el(),
            Tester::NsAttr(u) => id >= n && Some(attr().ns) == *u,
            Tester::NsEl(u) => el() && Some(row().ns) == *u,
            Tester::NamedAttr(l, u) => id >= n && Some(attr().local) == *l && Some(attr().ns) == *u,
            Tester::NamedEl(l, u) => el() && Some(row().local) == *l && Some(row().ns) == *u,
            Tester::AttrByName(l) => id >= n && Some(attr().name) == *l,
            Tester::ElByName(l) => el() && Some(row().name) == *l,
            Tester::ElStrict(l) => {
                el() && Some(row().local) == *l && row().ns == 0 && Some(row().name) == *l
            }
        }
    }
}

impl Run<'_, '_> {
    /// The nodes on `axis` from `id`, in the axis's own order (nearest first
    /// on a reverse axis), that pass `t`, added to `out`.
    #[allow(clippy::too_many_lines)]
    fn along(&mut self, axis: Axis, id: u32, t: &Tester, out: &mut Vec<u32>) -> Got<()> {
        let n = self.n;
        let attr = id >= n;
        let el = if attr {
            self.o.attrs[(id - n) as usize].owner
        } else {
            id
        };
        let o = self.o;
        let rows = &o.rows;
        match axis {
            Axis::Child => {
                if !attr {
                    let mut c = rows[id as usize].first;
                    while c != NONE {
                        self.spend(1)?;
                        if self.passes(t, c) {
                            out.push(c);
                        }
                        c = self.o.rows[c as usize].next;
                    }
                }
            }
            Axis::Attribute => {
                if !attr && rows[id as usize].kind == EL {
                    let (a0, an) = (rows[id as usize].a0, rows[id as usize].an);
                    for a in a0..a0 + an {
                        self.spend(1)?;
                        if !self.is_ns_decl(a) && self.passes(t, n + a) {
                            out.push(n + a);
                        }
                    }
                }
            }
            Axis::Itself => {
                if self.passes(t, id) {
                    out.push(id);
                }
            }
            Axis::Parent => {
                if attr {
                    if self.passes(t, el) {
                        out.push(el);
                    }
                } else {
                    let p = rows[id as usize].parent;
                    if p != NONE && self.passes(t, p) {
                        out.push(p);
                    }
                }
            }
            Axis::DescendantOrSelf | Axis::Descendant => {
                if axis == Axis::DescendantOrSelf && self.passes(t, id) {
                    out.push(id);
                }
                if !attr {
                    let last = rows[id as usize].sub;
                    self.spend(u64::from(last - id))?;
                    for k in id + 1..=last {
                        if self.passes(t, k) {
                            out.push(k);
                        }
                    }
                }
            }
            Axis::AncestorOrSelf | Axis::Ancestor => {
                if axis == Axis::AncestorOrSelf && self.passes(t, id) {
                    out.push(id);
                }
                let mut a = if attr { el } else { rows[id as usize].parent };
                while a != NONE {
                    self.spend(1)?;
                    if self.passes(t, a) {
                        out.push(a);
                    }
                    a = self.o.rows[a as usize].parent;
                }
            }
            Axis::FollowingSibling => {
                if !attr {
                    let mut c = rows[id as usize].next;
                    while c != NONE {
                        self.spend(1)?;
                        if self.passes(t, c) {
                            out.push(c);
                        }
                        c = self.o.rows[c as usize].next;
                    }
                }
            }
            Axis::PrecedingSibling => {
                let parent = rows[id.min(n - 1) as usize].parent;
                if !attr && parent != NONE {
                    let mut sibs = Vec::new();
                    let mut c = rows[parent as usize].first;
                    while c != NONE && c != id {
                        self.spend(1)?;
                        if self.passes(t, c) {
                            sibs.push(c);
                        }
                        c = self.o.rows[c as usize].next;
                    }
                    out.extend(sibs.into_iter().rev());
                }
            }
            Axis::Following => {
                let from = if attr {
                    el + 1
                } else {
                    rows[id as usize].sub + 1
                };
                self.spend(u64::from(n.saturating_sub(from)))?;
                for k in from..n {
                    if self.passes(t, k) {
                        out.push(k);
                    }
                }
            }
            Axis::Preceding => {
                self.spend(u64::from(el))?;
                // Everything before it that does not hold it: an ancestor's last row reaches past it.
                for k in (1..el).rev() {
                    if self.o.rows[k as usize].sub < el && self.passes(t, k) {
                        out.push(k);
                    }
                }
            }
            Axis::Namespace => {
                return Err(Halt::Said(XPathError::new(
                    "knobas does not read the namespace axis.",
                    0,
                )));
            }
        }
        Ok(())
    }

    /// `ids` in document order, each once.
    fn order(&self, ids: Vec<u32>) -> Vec<u32> {
        let mut last = -1.0;
        let sorted = ids.iter().all(|id| {
            let k = self.key(*id);
            let up = k > last;
            last = k;
            up
        });
        if sorted {
            return ids;
        }
        let mut keyed: Vec<(f64, u32)> = ids.into_iter().map(|id| (self.key(id), id)).collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = Vec::with_capacity(keyed.len());
        let mut prev = -1.0;
        for (k, id) in keyed {
            if k != prev {
                out.push(id);
            }
            prev = k;
        }
        out
    }

    fn apply_preds(&mut self, mut list: Vec<u32>, preds: &[Expr]) -> Got<Vec<u32>> {
        for pred in preds {
            let size = list.len();
            let mut kept = Vec::new();
            for (i, node) in list.iter().enumerate() {
                let v = self.ev(
                    pred,
                    &Ctx {
                        node: *node,
                        pos: i + 1,
                        size,
                    },
                )?;
                #[allow(clippy::cast_precision_loss)]
                let keep = match v {
                    Value::Num(x) => x == (i + 1) as f64,
                    other => self.bool(&other),
                };
                if keep {
                    kept.push(*node);
                }
            }
            list = kept;
        }
        Ok(list)
    }

    fn walk(&mut self, start: Vec<u32>, steps: &[Step]) -> Got<Vec<u32>> {
        let mut cur = start;
        let mut s = 0;
        while s < steps.len() {
            let mut st = steps[s].clone();
            // `//x` is every x under here: one pass over the rows, where no test asks for a position among siblings.
            if let Some(next) = steps.get(s + 1)
                && st.axis == Axis::DescendantOrSelf
                && st.test == Test::Node
                && st.preds.is_empty()
                && next.axis == Axis::Child
                && !next.preds.iter().any(positional)
            {
                st = Step {
                    axis: Axis::Descendant,
                    test: next.test.clone(),
                    preds: next.preds.clone(),
                };
                s += 1;
                // Nested starting points would give a row twice: keep the outermost.
                let mut tops = Vec::new();
                let mut reach: i64 = -1;
                for id in cur {
                    if id < self.n && i64::from(id) > reach {
                        tops.push(id);
                        reach = i64::from(self.o.rows[id as usize].sub);
                    }
                }
                cur = tops;
            }
            let t = self.tester(&st.test, st.axis)?;
            let mut out = Vec::new();
            for id in &cur {
                if st.preds.is_empty() {
                    self.along(st.axis, *id, &t, &mut out)?;
                } else {
                    let mut found = Vec::new();
                    self.along(st.axis, *id, &t, &mut found)?;
                    out.extend(self.apply_preds(found, &st.preds)?);
                }
            }
            cur = if st.axis.reverse() || cur.len() > 1 || st.axis == Axis::Following {
                self.order(out)
            } else {
                out
            };
            if cur.is_empty() {
                return Ok(cur);
            }
            s += 1;
        }
        Ok(cur)
    }
}

/// Whether a predicate could ask where its node stands: a number,
/// `position()` or `last()` outside a nested path.
fn positional(e: &Expr) -> bool {
    match e {
        Expr::Num(_) | Expr::Arith(..) | Expr::Neg(_) => true,
        Expr::Fn { name, args, .. } => {
            matches!(
                name.as_str(),
                "position"
                    | "last"
                    | "count"
                    | "string-length"
                    | "number"
                    | "sum"
                    | "floor"
                    | "ceiling"
                    | "round"
            ) || args.iter().any(positional)
        }
        Expr::And(a, b) | Expr::Or(a, b) | Expr::Cmp(_, a, b) => positional(a) || positional(b),
        Expr::Path { base, .. } => base.as_deref().is_some_and(positional),
        Expr::Filter(a, _) => positional(a),
        Expr::Lit(_) | Expr::Union(..) => false,
    }
}

/// `op` on two numbers, as JavaScript compares them.
fn cmp_num(op: &str, x: f64, y: f64) -> bool {
    match op {
        "=" => x == y,
        "!=" => x != y,
        "<" => x < y,
        "<=" => x <= y,
        ">" => x > y,
        _ => x >= y,
    }
}

/// `op` on two values of one kind where only `=` and `!=` are asked.
fn cmp_eq<T: PartialEq>(op: &str, x: &T, y: &T) -> bool {
    if op == "=" { x == y } else { x != y }
}

fn relational(op: &str) -> bool {
    op != "=" && op != "!="
}

impl Run<'_, '_> {
    fn str(&self, id: u32) -> String {
        self.o.string_of(id)
    }
    fn bool(&self, v: &Value) -> bool {
        match v {
            Value::Nodes(s) => !s.is_empty(),
            Value::Str(s) => !s.is_empty(),
            Value::Num(x) => *x != 0.0 && !x.is_nan(),
            Value::Bool(b) => *b,
        }
    }
    fn string(&self, v: &Value) -> String {
        match v {
            Value::Nodes(s) => s.first().map_or_else(String::new, |id| self.str(*id)),
            Value::Num(x) => num_str(*x),
            Value::Bool(b) => b.to_string(),
            Value::Str(s) => s.clone(),
        }
    }
    fn number(&self, v: &Value) -> f64 {
        match v {
            Value::Num(x) => *x,
            Value::Bool(b) => f64::from(u8::from(*b)),
            other => to_num(&self.string(other)),
        }
    }

    fn compare(&mut self, op: &str, a: &Value, b: &Value) -> Got<bool> {
        let rel = relational(op);
        let b01 = |b: bool| f64::from(u8::from(b));
        if let (Value::Nodes(a), Value::Nodes(b)) = (a, b) {
            if a.is_empty() || b.is_empty() {
                return Ok(false);
            }
            self.spend((a.len() + b.len()) as u64)?;
            if !rel {
                let seen: HashSet<String> = b.iter().map(|x| self.str(*x)).collect();
                if op == "=" {
                    return Ok(a.iter().any(|x| seen.contains(&self.str(*x))));
                }
                return Ok(a
                    .iter()
                    .any(|x| seen.len() > 1 || !seen.contains(&self.str(*x))));
            }
            let bs: Vec<f64> = b.iter().map(|x| to_num(&self.str(*x))).collect();
            return Ok(a.iter().any(|x| {
                let n = to_num(&self.str(*x));
                bs.iter().any(|y| cmp_num(op, n, *y))
            }));
        }
        if let (Value::Nodes(set), other, false) | (other, Value::Nodes(set), true) =
            (a, b, matches!(b, Value::Nodes(_)))
        {
            let flip = matches!(b, Value::Nodes(_));
            self.spend(set.len() as u64)?;
            if let Value::Bool(o) = other {
                let s = !set.is_empty();
                let (x, y) = if flip { (*o, s) } else { (s, *o) };
                return Ok(if rel {
                    cmp_num(op, b01(x), b01(y))
                } else {
                    cmp_eq(op, &x, &y)
                });
            }
            if matches!(other, Value::Num(_)) || rel {
                let n = self.number(other);
                return Ok(set.iter().any(|x| {
                    let m = to_num(&self.str(*x));
                    if flip {
                        cmp_num(op, n, m)
                    } else {
                        cmp_num(op, m, n)
                    }
                }));
            }
            let o = self.string(other);
            return Ok(set.iter().any(|x| cmp_eq(op, &self.str(*x), &o)));
        }
        if rel {
            return Ok(cmp_num(op, self.number(a), self.number(b)));
        }
        if matches!(a, Value::Bool(_)) || matches!(b, Value::Bool(_)) {
            return Ok(cmp_eq(op, &self.bool(a), &self.bool(b)));
        }
        if matches!(a, Value::Num(_)) || matches!(b, Value::Num(_)) {
            return Ok(cmp_num(op, self.number(a), self.number(b)));
        }
        Ok(cmp_eq(op, &self.string(a), &self.string(b)))
    }

    fn ev(&mut self, e: &Expr, ctx: &Ctx) -> Got<Value> {
        Ok(match e {
            Expr::Num(v) => Value::Num(*v),
            Expr::Lit(v) => Value::Str(v.clone()),
            Expr::Or(a, b) => {
                let a = self.ev(a, ctx)?;
                Value::Bool(
                    self.bool(&a) || {
                        let b = self.ev(b, ctx)?;
                        self.bool(&b)
                    },
                )
            }
            Expr::And(a, b) => {
                let a = self.ev(a, ctx)?;
                Value::Bool(
                    self.bool(&a) && {
                        let b = self.ev(b, ctx)?;
                        self.bool(&b)
                    },
                )
            }
            Expr::Cmp(op, a, b) => {
                let (a, b) = (self.ev(a, ctx)?, self.ev(b, ctx)?);
                Value::Bool(self.compare(op, &a, &b)?)
            }
            Expr::Neg(a) => {
                let a = self.ev(a, ctx)?;
                Value::Num(-self.number(&a))
            }
            Expr::Arith(op, a, b) => {
                let a = self.ev(a, ctx)?;
                let b = self.ev(b, ctx)?;
                let (a, b) = (self.number(&a), self.number(&b));
                Value::Num(match *op {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "div" => a / b,
                    _ => a % b,
                })
            }
            Expr::Union(a, b) => {
                let (Value::Nodes(mut a), Value::Nodes(b)) = (self.ev(a, ctx)?, self.ev(b, ctx)?)
                else {
                    return Err(Halt::Said(XPathError::new(
                        "| joins two sets of nodes; one side here is a value.",
                        0,
                    )));
                };
                a.extend(b);
                Value::Nodes(self.order(a))
            }
            Expr::Filter(a, preds) => {
                let Value::Nodes(a) = self.ev(a, ctx)? else {
                    return Err(Halt::Said(XPathError::new(
                        "A test in [ ] stands after a value, and can only stand after nodes.",
                        0,
                    )));
                };
                Value::Nodes(self.apply_preds(a, preds)?)
            }
            Expr::Path { abs, base, steps } => {
                let start = match base {
                    Some(base) => {
                        let Value::Nodes(b) = self.ev(base, ctx)? else {
                            return Err(Halt::Said(XPathError::new(
                                "A / stands after a value, and can only stand after nodes.",
                                0,
                            )));
                        };
                        b
                    }
                    None if *abs => vec![0],
                    None => vec![ctx.node],
                };
                Value::Nodes(self.walk(start, steps)?)
            }
            Expr::Fn { name, args, at } => self.call(name, args, *at, ctx)?,
        })
    }
}

impl Run<'_, '_> {
    #[allow(clippy::too_many_lines)]
    fn call(&mut self, name: &str, args: &[Expr], at: usize, ctx: &Ctx) -> Got<Value> {
        let n = self.n;
        let o = self.o;
        let nodes_of = |v: Value, said: &str| match v {
            Value::Nodes(s) => Ok(s),
            _ => Err(Halt::Said(XPathError::new(said.to_owned(), at))),
        };
        // The string of argument `i`, or of the context node where there is none.
        macro_rules! s {
            ($i:expr) => {
                if args.len() > $i {
                    let v = self.ev(&args[$i], ctx)?;
                    self.string(&v)
                } else {
                    self.str(ctx.node)
                }
            };
        }
        macro_rules! num {
            ($i:expr) => {{
                let v = self.ev(&args[$i], ctx)?;
                self.number(&v)
            }};
        }
        // The first node of argument 0, or the context node; `None` for an empty set.
        macro_rules! first {
            () => {
                if args.is_empty() {
                    Some(ctx.node)
                } else {
                    let v = self.ev(&args[0], ctx)?;
                    nodes_of(
                        v,
                        &format!("{name}() asks for nodes and was given a value."),
                    )?
                    .first()
                    .copied()
                }
            };
        }
        #[allow(clippy::cast_precision_loss)]
        Ok(match name {
            "last" => Value::Num(ctx.size as f64),
            "position" => Value::Num(ctx.pos as f64),
            "count" => {
                let v = self.ev(&args[0], ctx)?;
                Value::Num(nodes_of(v, "count() counts nodes and was given a value.")?.len() as f64)
            }
            "local-name" => Value::Str(match first!() {
                None => String::new(),
                Some(id) if id >= n => o.names[o.attrs[(id - n) as usize].local as usize].clone(),
                Some(id) => match o.rows[id as usize].kind {
                    EL => o.names[o.rows[id as usize].local as usize].clone(),
                    PI => o.names[o.rows[id as usize].name as usize].clone(),
                    _ => String::new(),
                },
            }),
            "name" => Value::Str(first!().map_or_else(String::new, |id| o.name_of(id).to_owned())),
            "namespace-uri" => Value::Str(match first!() {
                None => String::new(),
                Some(id) if id >= n => o.uris[o.attrs[(id - n) as usize].ns as usize].clone(),
                Some(id) if o.rows[id as usize].kind == EL => {
                    o.uris[o.rows[id as usize].ns as usize].clone()
                }
                Some(_) => String::new(),
            }),
            "string" => Value::Str(s!(0)),
            "concat" => {
                let mut out = String::new();
                for i in 0..args.len() {
                    out.push_str(&s!(i));
                }
                Value::Str(out)
            }
            "starts-with" => {
                let (a, b) = (s!(0), s!(1));
                Value::Bool(a.starts_with(&b))
            }
            "contains" => {
                let (a, b) = (s!(0), s!(1));
                Value::Bool(a.contains(&b))
            }
            "substring-before" => {
                let (a, b) = (s!(0), s!(1));
                Value::Str(a.find(&b).map_or_else(String::new, |i| a[..i].to_owned()))
            }
            "substring-after" => {
                let (a, b) = (s!(0), s!(1));
                Value::Str(
                    a.find(&b)
                        .map_or_else(String::new, |i| a[i + b.len()..].to_owned()),
                )
            }
            "substring" => {
                let a = s!(0);
                let from = js_round(num!(1));
                let len = if args.len() > 2 {
                    js_round(num!(2))
                } else {
                    f64::INFINITY
                };
                if from.is_nan() || len.is_nan() {
                    Value::Str(String::new())
                } else {
                    Value::Str(
                        a.chars()
                            .enumerate()
                            .filter(|(i, _)| {
                                let at = (i + 1) as f64;
                                at >= from && at < from + len
                            })
                            .map(|(_, c)| c)
                            .collect(),
                    )
                }
            }
            "string-length" => Value::Num(s!(0).chars().count() as f64),
            "normalize-space" => {
                let a = s!(0);
                Value::Str(
                    a.split([' ', '\t', '\r', '\n'])
                        .filter(|w| !w.is_empty())
                        .collect::<Vec<_>>()
                        .join(" "),
                )
            }
            "translate" => {
                let (a, from, to) = (s!(0), s!(1), s!(2));
                let from: Vec<char> = from.chars().collect();
                let to: Vec<char> = to.chars().collect();
                Value::Str(
                    a.chars()
                        .filter_map(|c| match from.iter().position(|f| *f == c) {
                            None => Some(c),
                            Some(i) => to.get(i).copied(),
                        })
                        .collect(),
                )
            }
            "boolean" => {
                let v = self.ev(&args[0], ctx)?;
                Value::Bool(self.bool(&v))
            }
            "not" => {
                let v = self.ev(&args[0], ctx)?;
                Value::Bool(!self.bool(&v))
            }
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            "lang" => Value::Bool(self.lang(&args[0], ctx)?),
            "number" => Value::Num(if args.is_empty() {
                to_num(&self.str(ctx.node))
            } else {
                num!(0)
            }),
            "sum" => {
                let v = self.ev(&args[0], ctx)?;
                let set = nodes_of(v, "sum() adds up nodes and was given a value.")?;
                self.spend(set.len() as u64)?;
                Value::Num(set.iter().map(|x| to_num(&self.str(*x))).sum())
            }
            "floor" => Value::Num(num!(0).floor()),
            "ceiling" => Value::Num(num!(0).ceil()),
            "round" => {
                let x = num!(0);
                Value::Num(if x.is_finite() { (x + 0.5).floor() } else { x })
            }
            _ => {
                return Err(Halt::Said(XPathError::new(
                    format!("XPath 1.0 has no {name}()."),
                    at,
                )));
            }
        })
    }

    fn lang(&mut self, arg: &Expr, ctx: &Ctx) -> Got<bool> {
        let v = self.ev(arg, ctx)?;
        let want = self.string(&v).to_lowercase();
        let (o, n) = (self.o, self.n);
        let mut a = if ctx.node >= n {
            o.attrs[(ctx.node - n) as usize].owner
        } else {
            ctx.node
        };
        while a != NONE {
            let row = &o.rows[a as usize];
            if row.kind == EL {
                for k in row.a0..row.a0 + row.an {
                    if o.names[o.attrs[k as usize].name as usize] == "xml:lang" {
                        let v = self.str(n + k).to_lowercase();
                        return Ok(v == want || v.starts_with(&format!("{want}-")));
                    }
                }
            }
            a = row.parent;
        }
        Ok(false)
    }
}
