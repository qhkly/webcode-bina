//! Small human-facing syntax; emits WML facts, never executable Rust text.
use std::collections::BTreeSet;
type R<T> = Result<T, String>;
struct Parser {
    tokens: Vec<String>,
    pos: usize,
    nodes: Vec<String>,
    facts: Vec<String>,
    values: BTreeSet<String>,
    depth: usize,
    bindings: Vec<(String, String)>,
}
impl Parser {
    fn peek(&self) -> &str {
        self.tokens.get(self.pos).map(String::as_str).unwrap_or("")
    }
    fn take(&mut self) -> R<String> {
        let t = self.tokens.get(self.pos).cloned().ok_or("unexpected EOF")?;
        self.pos += 1;
        Ok(t)
    }
    fn expect(&mut self, w: &str) -> R<()> {
        let v = self.take()?;
        if v == w {
            Ok(())
        } else {
            Err(format!("expected {w}, got {v}"))
        }
    }
    fn node(&mut self, op: &str, fields: &[(&str, String)]) -> String {
        let n = format!("e{}", self.nodes.len());
        self.nodes.push(format!("node {n}"));
        self.facts.push(format!("{n} op {op}"));
        self.facts
            .extend(fields.iter().map(|(k, v)| format!("{n} {k} {v}")));
        n
    }
    fn literal(&mut self, v: &str, op: &str) -> String {
        let id = if v == "true" || v == "false" {
            format!("v_{v}")
        } else {
            format!("v_{}", v.replace('-', "neg"))
        };
        if self.values.insert(id.clone()) {
            self.nodes.push(format!("node {id} label \"{v}\""))
        }
        self.node(op, &[("value", id)])
    }
    fn expr(&mut self, min: u8) -> R<String> {
        if self.depth >= 100 {
            return Err("syntax depth exceeded".into());
        }
        self.depth += 1;
        let result = self.inner(min);
        self.depth -= 1;
        result
    }
    fn inner(&mut self, min: u8) -> R<String> {
        let t = self.take()?;
        let mut a = match t.as_str() {
            "(" => {
                let n = self.expr(0)?;
                self.expect(")")?;
                n
            }
            "let" => {
                let name = self.take()?;
                if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    || [
                        "let", "if", "else", "true", "false", "fn", "main", "Int", "Bool",
                    ]
                    .contains(&name.as_str())
                {
                    return Err("invalid variable name".into());
                }
                self.expect(":")?;
                let ty = match self.take()?.as_str() {
                    "Int" => "type_int",
                    "Bool" => "type_bool",
                    _ => return Err("unknown variable type".into()),
                };
                self.expect("=")?;
                let init = self.expr(0)?;
                self.expect(";")?;
                let binding = format!("binding{}", self.nodes.len());
                self.nodes
                    .push(format!("node {binding} label \"variable:{name}\""));
                self.facts.push(format!("{binding} type_role {ty}"));
                self.bindings.push((name, binding.clone()));
                let body = self.expr(0);
                self.bindings.pop();
                self.node(
                    "letop",
                    &[
                        ("binding_role", binding),
                        ("init_role", init),
                        ("body", body?),
                    ],
                )
            }
            "if" => {
                let c = self.expr(0)?;
                self.expect("{")?;
                let y = self.expr(0)?;
                self.expect("}")?;
                self.expect("else")?;
                self.expect("{")?;
                let n = self.expr(0)?;
                self.expect("}")?;
                self.node(
                    "ifop",
                    &[("condition", c), ("then_role", y), ("else_role", n)],
                )
            }
            "true" | "false" => self.literal(&t, "bool"),
            "-" => {
                let n = self.take()?;
                let v = format!("-{n}");
                let parsed = v.parse::<i64>().map_err(|_| "expected signed i64")?;
                self.literal(&parsed.to_string(), "int")
            }
            _ => {
                if let Ok(parsed) = t.parse::<i64>() {
                    self.literal(&parsed.to_string(), "int")
                } else {
                    let binding = self
                        .bindings
                        .iter()
                        .rev()
                        .find(|(name, _)| name == &t)
                        .map(|(_, id)| id.clone())
                        .ok_or_else(|| format!("unknown variable {t}"))?;
                    self.node("refop", &[("binding_role", binding)])
                }
            }
        };
        loop {
            let (prec, op) = match self.peek() {
                "==" => (1, "eq"),
                "+" => (2, "add"),
                "-" => (2, "sub"),
                "*" => (3, "mul"),
                _ => break,
            };
            if prec < min {
                break;
            }
            self.take()?;
            let b = self.expr(prec + 1)?;
            a = self.node(op, &[("left", a), ("right", b)]);
        }
        Ok(a)
    }
}
pub fn graph(source: &str) -> R<String> {
    if source.len() > 65536 {
        return Err("source too large".into());
    }
    let mut tokens = Vec::new();
    let mut it = source.chars().peekable();
    while let Some(c) = it.next() {
        if c.is_whitespace() {
            continue;
        }
        if c.is_ascii_alphanumeric() || c == '_' {
            let mut t = String::from(c);
            while it
                .peek()
                .is_some_and(|x| x.is_ascii_alphanumeric() || *x == '_')
            {
                t.push(it.next().unwrap())
            }
            tokens.push(t);
        } else if (c == '=' && it.peek() == Some(&'=')) || (c == '-' && it.peek() == Some(&'>')) {
            tokens.push(format!("{c}{}", it.next().unwrap()));
        } else if "(){}+-*:=;".contains(c) {
            tokens.push(c.to_string())
        } else {
            return Err(format!("invalid character {c}"));
        }
        if tokens.len() > 4096 {
            return Err("token budget exceeded".into());
        }
    }
    let mut p = Parser {
        tokens,
        pos: 0,
        nodes: vec![],
        facts: vec![],
        values: BTreeSet::new(),
        depth: 0,
        bindings: vec![],
    };
    for t in ["fn", "main", "(", ")", "->"] {
        p.expect(t)?
    }
    let ty = p.take()?;
    let type_id = match ty.as_str() {
        "Int" => "type_int",
        "Bool" => "type_bool",
        _ => return Err("unknown result type".into()),
    };
    p.expect("{")?;
    let body = p.expr(0)?;
    p.expect("}")?;
    if !p.peek().is_empty() {
        return Err("unexpected trailing input".into());
    }
    let mut out = String::from("wml 0\n");
    for (id, label) in [
        ("main", "main"),
        ("letop", "let"),
        ("refop", "ref"),
        ("binding_role", "binding"),
        ("init_role", "init"),
        ("type_role", "type"),
        ("body", "body"),
        ("op", "op"),
        ("value", "value"),
        ("left", "left"),
        ("right", "right"),
        ("condition", "condition"),
        ("then_role", "then"),
        ("else_role", "else"),
        ("ifop", "if"),
        ("int", "int"),
        ("bool", "bool"),
        ("add", "add"),
        ("sub", "sub"),
        ("mul", "mul"),
        ("eq", "eq"),
        ("returns", "returns"),
        ("type_int", "IntType"),
        ("type_bool", "BoolType"),
    ] {
        out.push_str(&format!("node {id} label \"{label}\"\n"));
    }
    for n in p.nodes {
        out.push_str(&n);
        out.push('\n')
    }
    p.facts.push(format!("main body {body}"));
    p.facts.push(format!("main returns {type_id}"));
    for (i, f) in p.facts.iter().enumerate() {
        out.push_str(&format!("fact r{i}: {f}\n"))
    }
    Ok(out)
}
