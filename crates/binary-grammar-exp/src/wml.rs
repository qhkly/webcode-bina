//! # WML v0 — a minimal, deterministic TEXT SURFACE over the existing [`World`].
//!
//! Frozen spec (written before this file): `docs/decision/wml-v0-spec.md`. This module adds NO storage, NO new
//! semantics and NO new graph concepts: it parses a small declarative language and drives the public write API
//! of [`crate::grammar::World`] (`create_node`/`name`/`time_node`/`assert_fact`/`forget`/`declare_*`). Every
//! answer is read back through [`crate::semantics`]; a WML file contains no query and no expectation.
//!
//! Properties: single pass, line-ordered errors, no forward references, same text => same world (node numbering
//! is declaration order), a failed compile returns `Err` and drops the world (nothing leaks), no global state.
//! It is a PROTOTYPE: no persistence, no World -> WML printing (only the AST has a canonical form). Since
//! round 16 (`docs/decision/wml-scope-vs-condition-r16.md`) `scope X` compiles to the DISTINCT `ROLE_SCOPE`
//! axis — it is no longer a condition; the two roles cannot stand in for each other, and RoleScope is a
//! retrieval discipline inside this experiment, NOT a security boundary.

use std::collections::BTreeMap;

use binary_core::NodeId;
use binary_pattern::TimeSpec;

use crate::grammar::{AssertOutcome, FactSpec, World, META_BEFORE};
use crate::semantics;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    MissingHeader,
    UnsupportedVersion,
    Syntax,
    UnknownKeyword,
    ReservedWord,
    BadIdentifier,
    DuplicateId,
    DuplicateClause,
    UndeclaredId,
    UnknownFact,
    KindMismatch,
    NotATime,
    BadTime,
    SelfAlias,
    BeforeCycle,
    SupersedesOnRestatement,
}

/// `line` counts from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WmlError {
    pub line: usize,
    pub kind: ErrorKind,
    pub message: String,
}

fn err<T>(line: usize, kind: ErrorKind, message: impl Into<String>) -> Result<T, WmlError> {
    Err(WmlError { line, kind, message: message.into() })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decl {
    Node { id: String, label: Option<String> },
    Time { id: String, iso: String },
    Fact {
        id: String,
        negated: bool,
        subject: String,
        predicate: String,
        object: String,
        at: Option<String>,
        place: Option<String>,
        ifs: Vec<String>,
        scopes: Vec<String>,
        from: Vec<String>,
        supersedes: Vec<String>,
    },
    Forget(String),
    Alias { alias: String, canonical: String },
    Single(String),
    Symmetric(String),
    Transitive(String),
    Before { a: String, b: String },
}

/// The syntax tree: `(line, declaration)` in file order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub items: Vec<(usize, Decl)>,
}

const RESERVED: &[&str] = &[
    "wml", "node", "time", "fact", "forget", "alias", "single", "symmetric", "transitive", "before", "not", "at", "place", "if", "scope",
    "from", "supersedes", "label",
];

// ---------------------------------------------------------------------------------------------- lexing

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Word(String),
    Str(String),
    Colon,
    Comma,
}

fn lex(line_no: usize, raw: &str) -> Result<Vec<Tok>, WmlError> {
    let line = raw.strip_suffix('\r').unwrap_or(raw);
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            c if c.is_whitespace() => {
                chars.next();
            }
            '#' => break, // comment to end of line (a '#' inside a string never reaches here)
            ':' => {
                chars.next();
                out.push(Tok::Colon);
            }
            ',' => {
                chars.next();
                out.push(Tok::Comma);
            }
            '"' => {
                chars.next();
                let mut s = String::new();
                let mut closed = false;
                while let Some(ch) = chars.next() {
                    match ch {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' => match chars.next() {
                            Some('"') => s.push('"'),
                            Some('\\') => s.push('\\'),
                            Some(other) => return err(line_no, ErrorKind::Syntax, format!("illegal escape `\\{other}` (only \\\" and \\\\ are allowed)")),
                            None => return err(line_no, ErrorKind::Syntax, "string ends in a backslash"),
                        },
                        other => s.push(other),
                    }
                }
                if !closed {
                    return err(line_no, ErrorKind::Syntax, "unterminated string");
                }
                out.push(Tok::Str(s));
            }
            _ => {
                let mut w = String::new();
                while let Some(&ch) = chars.peek() {
                    if ch.is_whitespace() || matches!(ch, ':' | ',' | '"' | '#') {
                        break;
                    }
                    w.push(ch);
                    chars.next();
                }
                out.push(Tok::Word(w));
            }
        }
    }
    Ok(out)
}

// -------------------------------------------------------------------------------------------- line parser

struct Cursor<'a> {
    line: usize,
    toks: &'a [Tok],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn peek(&self) -> Option<&'a Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a Tok> {
        let t = self.toks.get(self.pos);
        self.pos += 1;
        t
    }

    fn is_word(&self, w: &str) -> bool {
        matches!(self.peek(), Some(Tok::Word(x)) if x == w)
    }

    fn end(&self) -> Result<(), WmlError> {
        match self.peek() {
            None => Ok(()),
            Some(t) => err(self.line, ErrorKind::Syntax, format!("unexpected {t:?} at the end of the line")),
        }
    }

    fn colon(&mut self) -> Result<(), WmlError> {
        match self.next() {
            Some(Tok::Colon) => Ok(()),
            other => err(self.line, ErrorKind::Syntax, format!("expected `:`, found {other:?}")),
        }
    }

    fn string(&mut self) -> Result<String, WmlError> {
        match self.next() {
            Some(Tok::Str(s)) => Ok(s.clone()),
            other => err(self.line, ErrorKind::Syntax, format!("expected a quoted string, found {other:?}")),
        }
    }

    /// An identifier: pattern first (BadIdentifier), then the reserved list (ReservedWord).
    fn id(&mut self) -> Result<String, WmlError> {
        match self.next() {
            Some(Tok::Word(w)) => {
                let mut cs = w.chars();
                let first_ok = cs.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
                if !first_ok || w.len() > 64 || !w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    return err(self.line, ErrorKind::BadIdentifier, format!("`{w}` is not a valid identifier ([A-Za-z_][A-Za-z0-9_]{{0,63}})"));
                }
                if RESERVED.contains(&w.as_str()) {
                    return err(self.line, ErrorKind::ReservedWord, format!("`{w}` is a reserved word"));
                }
                Ok(w.clone())
            }
            other => err(self.line, ErrorKind::Syntax, format!("expected an identifier, found {other:?}")),
        }
    }

    fn list(&mut self) -> Result<Vec<String>, WmlError> {
        let mut out = vec![self.id()?];
        while matches!(self.peek(), Some(Tok::Comma)) {
            self.next();
            out.push(self.id()?);
        }
        Ok(out)
    }
}

/// Parse ONE line. `Ok(None)` for a blank/comment line.
fn parse_line(line_no: usize, raw: &str) -> Result<Option<Decl>, WmlError> {
    let toks = lex(line_no, raw)?;
    if toks.is_empty() {
        return Ok(None);
    }
    let mut c = Cursor { line: line_no, toks: &toks, pos: 0 };
    let Some(Tok::Word(kw)) = c.next() else {
        return err(line_no, ErrorKind::Syntax, "a line must start with a keyword");
    };
    let decl = match kw.as_str() {
        "node" => {
            let id = c.id()?;
            let label = if c.is_word("label") {
                c.next();
                Some(c.string()?)
            } else {
                None
            };
            c.end()?;
            Decl::Node { id, label }
        }
        "time" => {
            let id = c.id()?;
            let iso = c.string()?;
            c.end()?;
            Decl::Time { id, iso }
        }
        "fact" => {
            let id = c.id()?;
            let negated = if c.is_word("not") {
                c.next();
                true
            } else {
                false
            };
            c.colon()?;
            let (subject, predicate, object) = (c.id()?, c.id()?, c.id()?);
            let (mut at, mut place) = (None, None);
            let (mut ifs, mut scopes, mut from, mut supersedes): (Option<Vec<String>>, Option<Vec<String>>, Option<Vec<String>>, Option<Vec<String>>) =
                (None, None, None, None);
            while let Some(t) = c.peek() {
                let Tok::Word(k) = t else {
                    return err(line_no, ErrorKind::Syntax, format!("unexpected {t:?}; expected a clause keyword"));
                };
                let k = k.clone();
                let dup = |name: &str| err::<()>(line_no, ErrorKind::DuplicateClause, format!("clause `{name}` appears twice in one fact"));
                match k.as_str() {
                    "at" => {
                        c.next();
                        if at.is_some() {
                            dup("at")?;
                        }
                        at = Some(c.id()?);
                    }
                    "place" => {
                        c.next();
                        if place.is_some() {
                            dup("place")?;
                        }
                        place = Some(c.id()?);
                    }
                    "if" => {
                        c.next();
                        if ifs.is_some() {
                            dup("if")?;
                        }
                        ifs = Some(c.list()?);
                    }
                    "scope" => {
                        c.next();
                        if scopes.is_some() {
                            dup("scope")?;
                        }
                        scopes = Some(c.list()?);
                    }
                    "from" => {
                        c.next();
                        if from.is_some() {
                            dup("from")?;
                        }
                        from = Some(c.list()?);
                    }
                    "supersedes" => {
                        c.next();
                        if supersedes.is_some() {
                            dup("supersedes")?;
                        }
                        supersedes = Some(c.list()?);
                    }
                    other => return err(line_no, ErrorKind::Syntax, format!("`{other}` is not a clause keyword")),
                }
            }
            Decl::Fact {
                id,
                negated,
                subject,
                predicate,
                object,
                at,
                place,
                ifs: ifs.unwrap_or_default(),
                scopes: scopes.unwrap_or_default(),
                from: from.unwrap_or_default(),
                supersedes: supersedes.unwrap_or_default(),
            }
        }
        "forget" => {
            let id = c.id()?;
            c.end()?;
            Decl::Forget(id)
        }
        "alias" => {
            let (alias, canonical) = (c.id()?, c.id()?);
            c.end()?;
            Decl::Alias { alias, canonical }
        }
        "single" | "symmetric" | "transitive" => {
            let p = c.id()?;
            c.end()?;
            match kw.as_str() {
                "single" => Decl::Single(p),
                "symmetric" => Decl::Symmetric(p),
                _ => Decl::Transitive(p),
            }
        }
        "before" => {
            let (a, b) = (c.id()?, c.id()?);
            c.end()?;
            Decl::Before { a, b }
        }
        other => return err(line_no, ErrorKind::UnknownKeyword, format!("`{other}` is not a WML declaration")),
    };
    Ok(Some(decl))
}

/// The header must be the first non-blank, non-comment line and read exactly `wml 0`.
fn check_header(line_no: usize, toks: &[Tok]) -> Result<(), WmlError> {
    match toks {
        [Tok::Word(w), Tok::Word(v)] if w == "wml" => {
            if v == "0" {
                Ok(())
            } else {
                err(line_no, ErrorKind::UnsupportedVersion, format!("this compiler reads `wml 0`, not `wml {v}`"))
            }
        }
        [Tok::Word(w), ..] if w == "wml" => err(line_no, ErrorKind::Syntax, "the header is exactly `wml 0`"),
        _ => err(line_no, ErrorKind::MissingHeader, "the first line must be `wml 0`"),
    }
}

/// Walk the text once, line by line, handing each parsed declaration to `visit` as soon as it is read, so that
/// the FIRST error in line order wins whether it is syntactic or semantic.
fn walk(text: &str, mut visit: impl FnMut(usize, Decl) -> Result<(), WmlError>) -> Result<(), WmlError> {
    let mut seen_header = false;
    for (i, raw) in text.split('\n').enumerate() {
        let line_no = i + 1;
        if !seen_header {
            let toks = lex(line_no, raw)?;
            if toks.is_empty() {
                continue;
            }
            check_header(line_no, &toks)?;
            seen_header = true;
            continue;
        }
        if let Some(decl) = parse_line(line_no, raw)? {
            visit(line_no, decl)?;
        }
    }
    if !seen_header {
        return err(1, ErrorKind::MissingHeader, "an empty document has no `wml 0` header");
    }
    Ok(())
}

/// Syntax only: the document as written.
pub fn parse(text: &str) -> Result<Document, WmlError> {
    let mut items = Vec::new();
    walk(text, |line, d| {
        items.push((line, d));
        Ok(())
    })?;
    Ok(Document { items })
}

// ------------------------------------------------------------------------------------------ canonical form

fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

impl Document {
    pub fn decls(&self) -> Vec<&Decl> {
        self.items.iter().map(|(_, d)| d).collect()
    }

    /// One declaration per line, fixed clause order (`at, place, if, scope, from, supersedes`), no comments,
    /// no blank lines, LF. Idempotent: `parse(canonical).canonical() == canonical`.
    pub fn canonical(&self) -> String {
        let mut out = String::from("wml 0\n");
        for (_, d) in &self.items {
            match d {
                Decl::Node { id, label } => {
                    out.push_str(&format!("node {id}"));
                    if let Some(l) = label {
                        out.push_str(&format!(" label {}", quote(l)));
                    }
                }
                Decl::Time { id, iso } => out.push_str(&format!("time {id} {}", quote(iso))),
                Decl::Fact { id, negated, subject, predicate, object, at, place, ifs, scopes, from, supersedes } => {
                    out.push_str(&format!("fact {id}{}: {subject} {predicate} {object}", if *negated { " not" } else { "" }));
                    if let Some(t) = at {
                        out.push_str(&format!(" at {t}"));
                    }
                    if let Some(p) = place {
                        out.push_str(&format!(" place {p}"));
                    }
                    for (kw, list) in [("if", ifs), ("scope", scopes), ("from", from), ("supersedes", supersedes)] {
                        if !list.is_empty() {
                            out.push_str(&format!(" {kw} {}", list.join(", ")));
                        }
                    }
                }
                Decl::Forget(f) => out.push_str(&format!("forget {f}")),
                Decl::Alias { alias, canonical } => out.push_str(&format!("alias {alias} {canonical}")),
                Decl::Single(p) => out.push_str(&format!("single {p}")),
                Decl::Symmetric(p) => out.push_str(&format!("symmetric {p}")),
                Decl::Transitive(p) => out.push_str(&format!("transitive {p}")),
                Decl::Before { a, b } => out.push_str(&format!("before {a} {b}")),
            }
            out.push('\n');
        }
        out
    }
}

// ------------------------------------------------------------------------------------------------ compile

#[derive(Debug, Clone, Copy)]
enum Kind {
    Node(NodeId),
    Time(NodeId),
    Fact,
}

/// A compiled world plus the file-local name tables. The tables exist so a test can find a node by its WML id;
/// they are NOT consulted to answer questions (answers come from `semantics::*` over the graph).
pub struct Compiled {
    pub world: World,
    nodes: BTreeMap<String, NodeId>,
    facts: BTreeMap<String, (NodeId, bool)>,
}

impl Compiled {
    /// The node a `node`/`time` id was compiled to.
    pub fn node(&self, id: &str) -> Option<NodeId> {
        self.nodes.get(id).copied()
    }

    /// The statement a `fact` id denotes (restatements share one statement).
    pub fn fact(&self, id: &str) -> Option<NodeId> {
        self.facts.get(id).map(|f| f.0)
    }

    /// Whether that `fact` line CREATED its statement (false = folded into an existing one).
    pub fn created(&self, id: &str) -> Option<bool> {
        self.facts.get(id).map(|f| f.1)
    }

    /// Every `node`/`time` id with its node, in id order.
    pub fn ids(&self) -> Vec<(String, NodeId)> {
        self.nodes.iter().map(|(k, v)| (k.clone(), *v)).collect()
    }
}

struct Builder {
    world: World,
    ns: BTreeMap<String, Kind>,
    nodes: BTreeMap<String, NodeId>,
    facts: BTreeMap<String, (NodeId, bool)>,
}

impl Builder {
    fn declare(&mut self, line: usize, id: &str, kind: Kind) -> Result<(), WmlError> {
        if self.ns.contains_key(id) {
            return err(line, ErrorKind::DuplicateId, format!("`{id}` is already declared (one namespace for node, time and fact ids)"));
        }
        self.ns.insert(id.to_string(), kind);
        Ok(())
    }

    /// A plain node (not a time, not a fact).
    fn node(&self, line: usize, id: &str) -> Result<NodeId, WmlError> {
        match self.ns.get(id) {
            None => err(line, ErrorKind::UndeclaredId, format!("`{id}` is not declared (declare it on an earlier line)")),
            Some(Kind::Node(n)) => Ok(*n),
            Some(Kind::Time(_)) => err(line, ErrorKind::KindMismatch, format!("`{id}` is a time, a node was expected")),
            Some(Kind::Fact) => err(line, ErrorKind::KindMismatch, format!("`{id}` is a fact, a node was expected")),
        }
    }

    fn time(&self, line: usize, id: &str) -> Result<NodeId, WmlError> {
        match self.ns.get(id) {
            None => err(line, ErrorKind::UndeclaredId, format!("`{id}` is not declared")),
            Some(Kind::Time(n)) => Ok(*n),
            Some(Kind::Node(_)) => err(line, ErrorKind::NotATime, format!("`{id}` is a plain node, a `time` was expected")),
            Some(Kind::Fact) => err(line, ErrorKind::NotATime, format!("`{id}` is a fact, a `time` was expected")),
        }
    }

    fn fact(&self, line: usize, id: &str) -> Result<NodeId, WmlError> {
        match self.ns.get(id) {
            None => err(line, ErrorKind::UnknownFact, format!("`{id}` is not a fact declared on an earlier line")),
            Some(Kind::Fact) => Ok(self.facts[id].0),
            Some(_) => err(line, ErrorKind::KindMismatch, format!("`{id}` is not a fact")),
        }
    }

    fn apply(&mut self, line: usize, d: Decl) -> Result<(), WmlError> {
        match d {
            Decl::Node { id, label } => {
                self.declare(line, &id, Kind::Node(NodeId(0)))?; // placeholder, replaced below
                let n = self.world.graph.create_node();
                if let Some(l) = label {
                    self.world.name(n, &l);
                }
                self.ns.insert(id.clone(), Kind::Node(n));
                self.nodes.insert(id, n);
            }
            Decl::Time { id, iso } => {
                if self.ns.contains_key(&id) {
                    return err(line, ErrorKind::DuplicateId, format!("`{id}` is already declared"));
                }
                let Some(spec) = TimeSpec::parse(&iso) else {
                    return err(line, ErrorKind::BadTime, format!("`{iso}` is not a readable time"));
                };
                let n = self.world.time_node(spec);
                self.ns.insert(id.clone(), Kind::Time(n));
                self.nodes.insert(id, n);
            }
            Decl::Fact { id, negated, subject, predicate, object, at, place, ifs, scopes, from, supersedes } => {
                if self.ns.contains_key(&id) {
                    return err(line, ErrorKind::DuplicateId, format!("`{id}` is already declared"));
                }
                let (s, p, o) = (self.node(line, &subject)?, self.node(line, &predicate)?, self.node(line, &object)?);
                let mut spec = FactSpec::new(s, p, o);
                spec.negated = negated;
                if let Some(t) = &at {
                    spec.time = Some(self.time(line, t)?);
                }
                if let Some(pl) = &place {
                    spec.place = Some(self.node(line, pl)?);
                }
                // Round 16: a scope is the DISTINCT ROLE_SCOPE axis, not a condition
                // (`docs/decision/wml-scope-vs-condition-r16.md`); the two must not fold together.
                for c in &ifs {
                    spec.conditions.push(self.node(line, c)?);
                }
                for s in &scopes {
                    spec.scopes.push(self.node(line, s)?);
                }
                for src in &from {
                    spec.sources.push(self.node(line, src)?);
                }
                for old in &supersedes {
                    spec.supersedes.push(self.fact(line, old)?);
                }
                let had_supersedes = !spec.supersedes.is_empty();
                let result = self.world.assert_fact(spec);
                let created = matches!(result.outcome, AssertOutcome::Created);
                if had_supersedes && !created {
                    return err(
                        line,
                        ErrorKind::SupersedesOnRestatement,
                        "this fact restates an existing proposition, so `supersedes` would be silently dropped; \
                         change the proposition (new object or context) to revise it",
                    );
                }
                self.ns.insert(id.clone(), Kind::Fact);
                self.facts.insert(id, (result.statement, created));
            }
            Decl::Forget(f) => {
                let stmt = self.fact(line, &f)?;
                self.world.forget(stmt);
            }
            Decl::Alias { alias, canonical } => {
                if alias == canonical {
                    return err(line, ErrorKind::SelfAlias, format!("`{alias}` cannot be an alias of itself"));
                }
                let (a, c) = (self.node(line, &alias)?, self.node(line, &canonical)?);
                self.world.declare_alias(a, c);
            }
            Decl::Single(p) => {
                let n = self.node(line, &p)?;
                self.world.declare_single_valued(n);
            }
            Decl::Symmetric(p) => {
                let n = self.node(line, &p)?;
                self.world.declare_symmetric(n);
            }
            Decl::Transitive(p) => {
                let n = self.node(line, &p)?;
                self.world.declare_transitive(n);
            }
            Decl::Before { a, b } => {
                let (ta, tb) = (self.time(line, &a)?, self.time(line, &b)?);
                // `a before b` would close a loop if `b` already reaches `a` (or they are the same instant).
                if ta == tb || semantics::related(&self.world, META_BEFORE, tb, ta).is_some() {
                    return err(line, ErrorKind::BeforeCycle, format!("`before {a} {b}` would make time run in a circle"));
                }
                self.world.declare_before(ta, tb);
            }
        }
        Ok(())
    }
}

/// Compile WML text into a [`World`]. Deterministic, single pass, no global state; on any error the partial
/// world is dropped and only the error is returned.
pub fn compile(text: &str) -> Result<Compiled, WmlError> {
    let mut b = Builder { world: World::new(), ns: BTreeMap::new(), nodes: BTreeMap::new(), facts: BTreeMap::new() };
    walk(text, |line, d| b.apply(line, d))?;
    Ok(Compiled { world: b.world, nodes: b.nodes, facts: b.facts })
}
