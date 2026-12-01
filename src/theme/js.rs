//! A small interpreter for the subset of JavaScript Mermaid's theme classes
//! are written in, so that theme variables derive exactly as in Mermaid 12.3,
//! JavaScript quirks included (`||` fallbacks, string concatenation, khroma
//! calls with missing arguments...).
//!
//! It runs the bodies of `constructor()` and `updateColors()` that
//! `tools/themes/extract.py` copies to `src/theme/js/`.

use std::collections::HashMap;
use std::sync::Arc as Rc;

use crate::color;
use crate::dom::js_num;

/// A JavaScript value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum V {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
    Str(Rc<str>),
    Obj(Rc<Vec<(String, V)>>),
    Arr(Rc<Vec<V>>),
}

impl V {
    pub(crate) fn str(s: &str) -> V {
        V::Str(s.into())
    }

    pub(crate) fn truthy(&self) -> bool {
        match self {
            V::Undef | V::Null => false,
            V::Bool(b) => *b,
            V::Num(n) => *n != 0.0 && !n.is_nan(),
            V::Str(s) => !s.is_empty(),
            V::Obj(_) | V::Arr(_) => true,
        }
    }

    pub(crate) fn is_nullish(&self) -> bool {
        matches!(self, V::Undef | V::Null)
    }

    /// JavaScript `String(value)`.
    pub(crate) fn to_js_string(&self) -> String {
        match self {
            V::Undef => "undefined".into(),
            V::Null => "null".into(),
            V::Bool(b) => b.to_string(),
            V::Num(n) => js_num(*n),
            V::Str(s) => s.to_string(),
            V::Obj(_) => "[object Object]".into(),
            V::Arr(a) => a
                .iter()
                .map(|v| {
                    if v.is_nullish() {
                        String::new()
                    } else {
                        v.to_js_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(","),
        }
    }

    /// JavaScript `Number(value)`.
    pub(crate) fn to_num(&self) -> f64 {
        match self {
            V::Undef => f64::NAN,
            V::Null => 0.0,
            V::Bool(b) => f64::from(u8::from(*b)),
            V::Num(n) => *n,
            V::Str(s) => {
                let t = s.trim();
                if t.is_empty() {
                    0.0
                } else {
                    t.parse().unwrap_or(f64::NAN)
                }
            }
            V::Obj(_) => f64::NAN,
            V::Arr(a) => match a.len() {
                0 => 0.0,
                1 => V::str(&a[0].to_js_string()).to_num(),
                _ => f64::NAN,
            },
        }
    }

    pub(crate) fn get(&self, key: &str) -> V {
        match self {
            V::Obj(o) => o
                .iter()
                .find(|(k, _)| k == key)
                .map_or(V::Undef, |(_, v)| v.clone()),
            V::Arr(a) if key == "length" => V::Num(a.len() as f64),
            V::Arr(a) => key
                .parse::<usize>()
                .ok()
                .and_then(|i| a.get(i).cloned())
                .unwrap_or(V::Undef),
            V::Str(s) if key == "length" => V::Num(s.encode_utf16().count() as f64),
            _ => V::Undef,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Id(String),
    Num(f64),
    Str(String),
    P(&'static str),
}

const PUNCT: &[&str] = &[
    "===", "!==", "...", "??", "?.", "||", "&&", "==", "!=", "<=", ">=", "++", "--", "+=", "-=",
    "=>", "{", "}", "(", ")", "[", "]", ";", ",", ":", ".", "?", "=", "+", "-", "*", "/", "%", "<",
    ">", "!",
];

fn lex(src: &str) -> Vec<Tok> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') {
                i += 1;
            }
            out.push(Tok::Id(src[s..i].to_string()));
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            let s = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
                i += 1;
                if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
                    i += 1;
                }
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            out.push(Tok::Num(src[s..i].parse().unwrap_or(f64::NAN)));
        } else if c == b'\'' || c == b'"' || c == b'`' {
            let q = c;
            i += 1;
            let mut s = String::new();
            while i < b.len() && b[i] != q {
                if b[i] == b'\\' && i + 1 < b.len() {
                    i += 1;
                    s.push(match b[i] {
                        b'n' => '\n',
                        b't' => '\t',
                        _ => b[i] as char,
                    });
                    i += 1;
                } else {
                    let ch = src[i..].chars().next().unwrap();
                    s.push(ch);
                    i += ch.len_utf8();
                }
            }
            i += 1;
            out.push(Tok::Str(s));
        } else {
            let p = PUNCT
                .iter()
                .find(|p| src[i..].starts_with(**p))
                .unwrap_or_else(|| panic!("theme lexer: unexpected {:?}", c as char));
            i += p.len();
            out.push(Tok::P(p));
        }
    }
    out
}

#[derive(Debug)]
enum E {
    Lit(V),
    This,
    Var(String),
    Member(Box<E>, Box<E>),
    Call(String, Vec<E>),
    Obj(Vec<(String, E)>),
    Arr(Vec<E>),
    Not(Box<E>),
    Neg(Box<E>),
    Plus(Box<E>),
    Bin(&'static str, Box<E>, Box<E>),
    Cond(Box<E>, Box<E>, Box<E>),
    /// `object.method(args)`: only `forEach` and `this.updateColors()`.
    Method(Box<E>, String, Vec<E>),
    /// `(a, b) => { ... }`.
    Arrow(Vec<String>, Vec<S>),
}

#[derive(Debug)]
enum S {
    Assign(E, E),
    Decl(String, E),
    If(E, Box<S>, Option<Box<S>>),
    For(Box<S>, E, Box<S>, Box<S>),
    Block(Vec<S>),
    Inc(String),
    Expr(E),
}

struct Parser {
    t: Vec<Tok>,
    i: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn is(&self, p: &str) -> bool {
        matches!(self.peek(), Some(Tok::P(q)) if *q == p)
    }
    fn eat(&mut self, p: &str) -> bool {
        if self.is(p) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, p: &str) {
        assert!(
            self.eat(p),
            "theme parser: expected {p} at {:?}",
            self.peek()
        );
    }
    fn ident(&mut self) -> String {
        match self.t.get(self.i).cloned() {
            Some(Tok::Id(s)) => {
                self.i += 1;
                s
            }
            t => panic!("theme parser: expected identifier, got {t:?}"),
        }
    }
    fn is_id(&self, s: &str) -> bool {
        matches!(self.peek(), Some(Tok::Id(x)) if x == s)
    }

    fn stmts(&mut self) -> Vec<S> {
        let mut out = Vec::new();
        while self.peek().is_some() && !self.is("}") {
            out.push(self.stmt());
        }
        out
    }

    fn stmt(&mut self) -> S {
        if self.eat("{") {
            let b = self.stmts();
            self.expect("}");
            return S::Block(b);
        }
        if self.eat(";") {
            return S::Block(Vec::new());
        }
        if self.is_id("const") || self.is_id("let") || self.is_id("var") {
            self.i += 1;
            let name = self.ident();
            self.expect("=");
            let e = self.expr();
            self.eat(";");
            return S::Decl(name, e);
        }
        if self.is_id("if") {
            self.i += 1;
            self.expect("(");
            let c = self.expr();
            self.expect(")");
            let a = self.stmt();
            let b = if self.is_id("else") {
                self.i += 1;
                Some(Box::new(self.stmt()))
            } else {
                None
            };
            return S::If(c, Box::new(a), b);
        }
        if self.is_id("for") {
            self.i += 1;
            self.expect("(");
            let init = self.stmt();
            let cond = self.expr();
            self.expect(";");
            let upd = self.simple();
            self.expect(")");
            let body = self.stmt();
            return S::For(Box::new(init), cond, Box::new(upd), Box::new(body));
        }
        let s = self.simple();
        self.eat(";");
        s
    }

    fn simple(&mut self) -> S {
        let e = self.expr();
        if self.eat("=") {
            let v = self.expr();
            return S::Assign(e, v);
        }
        if self.eat("++") {
            if let E::Var(n) = e {
                return S::Inc(n);
            }
            panic!("theme parser: ++ on non-variable");
        }
        S::Expr(e)
    }

    fn expr(&mut self) -> E {
        let c = self.logical();
        if self.eat("?") {
            let a = self.expr();
            self.expect(":");
            let b = self.expr();
            return E::Cond(Box::new(c), Box::new(a), Box::new(b));
        }
        c
    }

    fn logical(&mut self) -> E {
        let mut l = self.and();
        loop {
            let op = if self.eat("||") {
                "||"
            } else if self.eat("??") {
                "??"
            } else {
                return l;
            };
            let r = self.and();
            l = E::Bin(op, Box::new(l), Box::new(r));
        }
    }

    fn and(&mut self) -> E {
        let mut l = self.equality();
        while self.eat("&&") {
            let r = self.equality();
            l = E::Bin("&&", Box::new(l), Box::new(r));
        }
        l
    }

    fn binary(&mut self, ops: &[&'static str], next: fn(&mut Parser) -> E) -> E {
        let mut l = next(self);
        'outer: loop {
            for &op in ops {
                if self.eat(op) {
                    let r = next(self);
                    l = E::Bin(op, Box::new(l), Box::new(r));
                    continue 'outer;
                }
            }
            return l;
        }
    }

    fn equality(&mut self) -> E {
        self.binary(&["===", "!==", "==", "!="], Parser::relational)
    }
    fn relational(&mut self) -> E {
        self.binary(&["<=", ">=", "<", ">"], Parser::additive)
    }
    fn additive(&mut self) -> E {
        self.binary(&["+", "-"], Parser::multiplicative)
    }
    fn multiplicative(&mut self) -> E {
        self.binary(&["*", "/", "%"], Parser::unary)
    }

    fn unary(&mut self) -> E {
        if self.eat("!") {
            return E::Not(Box::new(self.unary()));
        }
        if self.eat("-") {
            return E::Neg(Box::new(self.unary()));
        }
        if self.eat("+") {
            return E::Plus(Box::new(self.unary()));
        }
        self.postfix()
    }

    fn postfix(&mut self) -> E {
        let mut e = self.primary();
        loop {
            if self.eat(".") || self.eat("?.") {
                if self.is("[") {
                    continue;
                }
                let k = self.ident();
                if self.eat("(") {
                    let mut args = Vec::new();
                    while !self.eat(")") {
                        args.push(self.expr());
                        self.eat(",");
                    }
                    e = E::Method(Box::new(e), k, args);
                    continue;
                }
                e = E::Member(Box::new(e), Box::new(E::Lit(V::str(&k))));
            } else if self.eat("[") {
                let k = self.expr();
                self.expect("]");
                e = E::Member(Box::new(e), Box::new(k));
            } else if self.is("(") {
                let E::Var(name) = e else {
                    panic!("theme parser: call on non-identifier");
                };
                self.i += 1;
                let mut args = Vec::new();
                while !self.eat(")") {
                    args.push(self.expr());
                    self.eat(",");
                }
                e = E::Call(name, args);
            } else {
                return e;
            }
        }
    }

    fn primary(&mut self) -> E {
        match self.t.get(self.i).cloned() {
            Some(Tok::Num(n)) => {
                self.i += 1;
                E::Lit(V::Num(n))
            }
            Some(Tok::Str(s)) => {
                self.i += 1;
                E::Lit(V::str(&s))
            }
            Some(Tok::Id(id)) => {
                self.i += 1;
                match id.as_str() {
                    "this" => E::This,
                    "true" => E::Lit(V::Bool(true)),
                    "false" => E::Lit(V::Bool(false)),
                    "null" => E::Lit(V::Null),
                    "undefined" => E::Lit(V::Undef),
                    _ => E::Var(id),
                }
            }
            Some(Tok::P("(")) => {
                // `(a, b) => { ... }`
                let mut j = self.i + 1;
                let mut params = Vec::new();
                while let Some(Tok::Id(p)) = self.t.get(j) {
                    params.push(p.clone());
                    j += 1;
                    if self.t.get(j) == Some(&Tok::P(",")) {
                        j += 1;
                    }
                }
                if self.t.get(j) == Some(&Tok::P(")")) && self.t.get(j + 1) == Some(&Tok::P("=>")) {
                    self.i = j + 2;
                    self.expect("{");
                    let body = self.stmts();
                    self.expect("}");
                    return E::Arrow(params, body);
                }
                self.i += 1;
                let e = self.expr();
                self.expect(")");
                e
            }
            Some(Tok::P("{")) => {
                self.i += 1;
                let mut fields = Vec::new();
                while !self.eat("}") {
                    let k = match self.t.get(self.i).cloned() {
                        Some(Tok::Id(k) | Tok::Str(k)) => k,
                        Some(Tok::Num(n)) => js_num(n),
                        t => panic!("theme parser: bad object key {t:?}"),
                    };
                    self.i += 1;
                    self.expect(":");
                    fields.push((k, self.expr()));
                    self.eat(",");
                }
                E::Obj(fields)
            }
            Some(Tok::P("[")) => {
                self.i += 1;
                let mut items = Vec::new();
                while !self.eat("]") {
                    items.push(self.expr());
                    self.eat(",");
                }
                E::Arr(items)
            }
            t => panic!("theme parser: unexpected {t:?}"),
        }
    }
}

/// A parsed theme: its constructor and `updateColors` statements.
pub(crate) struct Program {
    constructor: Vec<S>,
    update: Vec<S>,
}

pub(crate) fn compile(src: &str) -> Program {
    let (ctor, update) = src.split_once("\n@@\n").expect("theme source sections");
    let parse = |s: &str| {
        let mut p = Parser { t: lex(s), i: 0 };
        let out = p.stmts();
        assert!(p.peek().is_none(), "theme parser: trailing {:?}", p.peek());
        out
    };
    Program {
        constructor: parse(ctor),
        update: parse(update),
    }
}

/// The theme object (`this`) the statements run against.
#[derive(Default, Clone)]
pub(crate) struct Env {
    pub(crate) this: HashMap<String, V>,
    locals: Vec<(String, V)>,
    update: Option<&'static Program>,
}

impl Env {
    pub(crate) fn get(&self, k: &str) -> V {
        self.this.get(k).cloned().unwrap_or(V::Undef)
    }

    fn local(&self, k: &str) -> V {
        self.locals
            .iter()
            .rev()
            .find(|(n, _)| n == k)
            .map_or(V::Undef, |(_, v)| v.clone())
    }

    pub(crate) fn run_constructor(&mut self, p: &'static Program) {
        self.update = Some(p);
        for s in &p.constructor {
            self.exec(s);
        }
    }

    pub(crate) fn run_update(&mut self, p: &Program) {
        for s in &p.update {
            self.exec(s);
        }
    }

    fn exec(&mut self, s: &S) {
        match s {
            S::Assign(target, e) => {
                let v = self.eval(e);
                match target {
                    E::Member(obj, key) if matches!(**obj, E::This) => {
                        let k = self.eval(key).to_js_string();
                        self.this.insert(k, v);
                    }
                    E::Var(n) => {
                        if let Some(slot) = self.locals.iter_mut().rev().find(|(x, _)| x == n) {
                            slot.1 = v;
                        }
                    }
                    _ => {}
                }
            }
            S::Decl(n, e) => {
                let v = self.eval(e);
                self.locals.push((n.clone(), v));
            }
            S::If(c, a, b) => {
                if self.eval(c).truthy() {
                    self.exec(a);
                } else if let Some(b) = b {
                    self.exec(b);
                }
            }
            S::For(init, cond, upd, body) => {
                let depth = self.locals.len();
                self.exec(init);
                let mut guard = 0;
                while self.eval(cond).truthy() && guard < 10_000 {
                    self.exec(body);
                    self.exec(upd);
                    guard += 1;
                }
                self.locals.truncate(depth);
            }
            S::Block(b) => {
                let depth = self.locals.len();
                for s in b {
                    self.exec(s);
                }
                self.locals.truncate(depth);
            }
            S::Inc(n) => {
                if let Some(slot) = self.locals.iter_mut().rev().find(|(x, _)| x == n) {
                    slot.1 = V::Num(slot.1.to_num() + 1.0);
                }
            }
            S::Expr(E::Method(obj, name, args)) => match (name.as_str(), &args[..]) {
                ("updateColors", []) if matches!(**obj, E::This) => {
                    if let Some(p) = self.update {
                        self.run_update(p);
                    }
                }
                ("forEach", [E::Arrow(params, body)]) => {
                    let V::Arr(items) = self.eval(obj) else {
                        return;
                    };
                    for (i, item) in items.iter().enumerate() {
                        let depth = self.locals.len();
                        let values = [item.clone(), V::Num(i as f64)];
                        for (p, v) in params.iter().zip(values) {
                            self.locals.push((p.clone(), v));
                        }
                        for s in body {
                            self.exec(s);
                        }
                        self.locals.truncate(depth);
                    }
                }
                _ => {}
            },
            S::Expr(e) => {
                self.eval(e);
            }
        }
    }

    fn eval(&self, e: &E) -> V {
        match e {
            E::Lit(v) => v.clone(),
            E::This => V::Undef,
            E::Var(n) => self.local(n),
            E::Member(obj, key) => {
                let k = self.eval(key);
                if matches!(**obj, E::This) {
                    return self.get(&k.to_js_string());
                }
                let k = match k {
                    V::Num(n) => js_num(n),
                    k => k.to_js_string(),
                };
                self.eval(obj).get(&k)
            }
            E::Call(name, args) => {
                let a: Vec<V> = args.iter().map(|x| self.eval(x)).collect();
                call(name, &a)
            }
            E::Obj(fields) => V::Obj(Rc::new(
                fields
                    .iter()
                    .map(|(k, x)| (k.clone(), self.eval(x)))
                    .collect(),
            )),
            E::Arr(items) => V::Arr(Rc::new(items.iter().map(|x| self.eval(x)).collect())),
            E::Not(x) => V::Bool(!self.eval(x).truthy()),
            E::Neg(x) => V::Num(-self.eval(x).to_num()),
            E::Plus(x) => V::Num(self.eval(x).to_num()),
            E::Method(..) | E::Arrow(..) => V::Undef,
            E::Cond(c, a, b) => {
                if self.eval(c).truthy() {
                    self.eval(a)
                } else {
                    self.eval(b)
                }
            }
            E::Bin(op, l, r) => {
                let lv = self.eval(l);
                match *op {
                    "||" => {
                        return if lv.truthy() { lv } else { self.eval(r) };
                    }
                    "&&" => {
                        return if lv.truthy() { self.eval(r) } else { lv };
                    }
                    "??" => {
                        return if lv.is_nullish() { self.eval(r) } else { lv };
                    }
                    _ => {}
                }
                let rv = self.eval(r);
                binary(op, &lv, &rv)
            }
        }
    }
}

fn loose_eq(a: &V, b: &V) -> bool {
    match (a, b) {
        (x, y) if x.is_nullish() && y.is_nullish() => true,
        (x, _) | (_, x) if x.is_nullish() => false,
        (V::Str(x), V::Str(y)) => x == y,
        (V::Obj(_) | V::Arr(_), _) | (_, V::Obj(_) | V::Arr(_)) => a == b,
        _ => a.to_num() == b.to_num(),
    }
}

fn binary(op: &str, a: &V, b: &V) -> V {
    match op {
        "+" => {
            let prim = |v: &V| matches!(v, V::Str(_) | V::Obj(_) | V::Arr(_));
            if prim(a) || prim(b) {
                V::str(&(a.to_js_string() + &b.to_js_string()))
            } else {
                V::Num(a.to_num() + b.to_num())
            }
        }
        "-" => V::Num(a.to_num() - b.to_num()),
        "*" => V::Num(a.to_num() * b.to_num()),
        "/" => V::Num(a.to_num() / b.to_num()),
        "%" => V::Num(a.to_num() % b.to_num()),
        "===" => V::Bool(a == b && !matches!(a, V::Num(n) if n.is_nan())),
        "!==" => V::Bool(!(a == b && !matches!(a, V::Num(n) if n.is_nan()))),
        "==" => V::Bool(loose_eq(a, b)),
        "!=" => V::Bool(!loose_eq(a, b)),
        "<" | ">" | "<=" | ">=" => {
            if let (V::Str(x), V::Str(y)) = (a, b) {
                let ord = x.encode_utf16().cmp(y.encode_utf16());
                return V::Bool(match op {
                    "<" => ord.is_lt(),
                    ">" => ord.is_gt(),
                    "<=" => ord.is_le(),
                    _ => ord.is_ge(),
                });
            }
            let (x, y) = (a.to_num(), b.to_num());
            V::Bool(match op {
                "<" => x < y,
                ">" => x > y,
                "<=" => x <= y,
                _ => x >= y,
            })
        }
        _ => V::Undef,
    }
}

/// Calls one of the functions the theme files import (khroma's and
/// `mkBorder`). A color khroma cannot read makes Mermaid throw; here the call
/// yields `undefined` instead.
fn call(name: &str, a: &[V]) -> V {
    let arg = |i: usize| a.get(i).cloned().unwrap_or(V::Undef);
    let color = |i: usize| match arg(i) {
        V::Str(s) if color::is_valid(&s) => Some(s),
        _ => None,
    };
    let num = |i: usize| arg(i).to_num();
    let s = |x: String| V::str(&x);
    match name {
        "adjust" => {
            let Some(c) = color(0) else { return V::Undef };
            let V::Obj(ch) = arg(1) else {
                return s(color::adjust_channels(&c, &[]));
            };
            let deltas: Vec<(char, f64)> = ch
                .iter()
                .filter(|(_, v)| v.truthy())
                .filter_map(|(k, v)| Some((k.chars().next()?, v.to_num())))
                .collect();
            s(color::adjust_channels(&c, &deltas))
        }
        "darken" => color(0).map_or(V::Undef, |c| s(color::darken(&c, num(1)))),
        "lighten" => color(0).map_or(V::Undef, |c| s(color::lighten(&c, num(1)))),
        "invert" => color(0).map_or(V::Undef, |c| s(color::invert(&c))),
        "isDark" => color(0).map_or(V::Undef, |c| V::Bool(color::is_dark(&c))),
        "rgba" => match arg(0) {
            V::Num(r) => s(color::rgba(
                r,
                num(1),
                a.get(2).map_or(0.0, V::to_num),
                a.get(3).map_or(1.0, V::to_num),
            )),
            _ => color(0).map_or(V::Undef, |c| s(color::with_alpha(&c, num(1)))),
        },
        "mkBorder" => {
            let Some(c) = color(0) else { return V::Undef };
            let l = if arg(1).truthy() { 10.0 } else { -10.0 };
            s(color::adjust_channels(&c, &[('s', -40.0), ('l', l)]))
        }
        _ => V::Undef,
    }
}
