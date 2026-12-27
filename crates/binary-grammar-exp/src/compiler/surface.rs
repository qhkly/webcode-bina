//! Small human-facing syntax; emits WML facts, never executable Rust text.
use std::collections::{BTreeMap, BTreeSet};
use super::diagnostic::{SourceDiagnostic, SourceSpan};
type R<T> = Result<T, String>;
#[derive(Default)]
struct ParseTrace {
    nodes: BTreeMap<String, (usize, usize)>,
    error: Option<(usize, usize)>,
}
struct Parser<'a> {
    trace: Option<&'a mut ParseTrace>,
    operators: Option<&'a super::Program>,
    arithmetic: Option<(&'a super::Program, bool)>,
    tokens: Vec<String>,
    pos: usize,
    nodes: Vec<String>,
    facts: Vec<String>,
    values: BTreeSet<String>,
    depth: usize,
    bindings: Vec<(String, String)>,
    iteration_kinds: BTreeMap<String, crate::collections::IterationKind>,
    functions: BTreeSet<String>,
    calls: BTreeSet<String>,
    call_sites: Vec<(usize, String, String)>,
    audit: Option<bool>,
    report: super::BootstrapFrontendReport,
    decline_reason: String,
}
impl Parser<'_> {
    // Serialize names in table order; only Bina compares their bytes.
    fn bina_name_index<'n>(
        program: &super::Program, name: &str, names: impl Iterator<Item=&'n str>,
    ) -> R<Option<usize>> {
        use super::{Bytes, Val};
        let mut table = Vec::new();
        let mut offsets = Vec::new();
        for n in names {
            offsets.push(table.len());
            let len = u16::try_from(n.len()).map_err(|_| "binding name limit")?;
            table.extend_from_slice(n.as_bytes());
            table.extend_from_slice(&len.to_be_bytes());
        }
        let result = program.call_export("resolve_binding", &[
            Val::Bytes(Bytes::new(name.as_bytes())?),
            Val::Bytes(Bytes::new(&table)?),
        ])?;
        let Val::Int(offset) = result else { return Err("invalid Bina binding result".into()); };
        if offset == -1 { return Ok(None); }
        let offset = usize::try_from(offset).map_err(|_| "invalid Bina binding offset")?;
        Ok(Some(offsets.binary_search(&offset).map_err(|_| "invalid Bina binding offset")?))
    }
    fn resolve_local(&mut self, name: &str) -> R<Option<String>> {
        if let Some((program, true)) = self.arithmetic {
            if program.exports().iter().any(|f| f.name == "resolve_binding") {
                let index = Self::bina_name_index(program, name, self.bindings.iter().map(|(n, _)| n.as_str()))?;
                self.report.bina_binding_lookups += 1;
                return Ok(index.map(|i| self.bindings[i].1.clone()));
            }
        }
        if self.audit.is_some() { self.report.reference_binding_lookups += 1; }
        Ok(self.bindings.iter().rev().find(|(n, _)| n == name).map(|(_, id)| id.clone()))
    }
    fn resolve_global(&mut self, name: &str) -> R<Option<String>> {
        if let Some((program, true)) = self.arithmetic {
            if program.exports().iter().any(|f| f.name == "resolve_binding") {
                let index = Self::bina_name_index(program, name, self.functions.iter().map(String::as_str))?;
                self.report.bina_function_lookups += 1;
                return Ok(index.and_then(|i| self.functions.iter().nth(i).cloned()));
            }
        }
        if self.audit.is_some() { self.report.reference_function_lookups += 1; }
        Ok(self.functions.get(name).cloned())
    }
    fn operator(&self) -> R<Option<(u8, &'static str)>> {
        let token = self.peek();
        if let Some(program) = self.operators {
            use super::{Bytes, Val};
            let code = match program.call_export(
                "operator_rule",
                &[Val::Bytes(Bytes::new(token.as_bytes())?)],
            )? {
                Val::Int(value) => value,
                _ => return Err("operator rule must return Int".into()),
            };
            if code == 0 {
                return Ok(None);
            }
            // Packed production: upper bits are precedence; low four
            // select a fixed graph operation, never arbitrary graph text.
            if !(17..=107).contains(&code) {
                return Err("invalid operator rule".into());
            }
            let precedence = (code / 16) as u8;
            let operation = match code % 16 {
                1 => "or",
                2 => "and",
                3 => "eq",
                4 => "ne",
                5 => "lt",
                6 => "le",
                7 => "gt",
                8 => "ge",
                9 => "add",
                10 => "sub",
                11 => "mul",
                _ => return Err("invalid operator code".into()),
            };
            if token.is_empty() {
                return Err("operator rule cannot consume EOF".into());
            }
            return Ok(Some((precedence, operation)));
        }
        Ok(Some(match token {
            "||" => (1, "or"),
            "&&" => (2, "and"),
            "==" => (6, "eq"),
            "!=" => (6, "ne"),
            "<" => (7, "lt"),
            "<=" => (7, "le"),
            ">" => (7, "gt"),
            ">=" => (7, "ge"),
            "+" => (9, "add"),
            "-" => (9, "sub"),
            "*" => (10, "mul"),
            "/" => (10, "div"),
            "%" => (10, "rem"),
            "&" => (5, "bit_and"),
            "|" => (3, "bit_or"),
            "^" => (4, "bit_xor"),
            "<<" => (8, "shl"),
            ">>" => (8, "shr"),

            _ => return Ok(None),
        }))
    }
    fn peek(&self) -> &str {
        self.tokens.get(self.pos).map(String::as_str).unwrap_or("")
    }
    fn mark_error(&mut self, start: usize, end: usize) {
        if let Some(trace) = self.trace.as_deref_mut() {
            if trace.error.is_none() {
                trace.error = Some((start, end));
            }
        }
    }
    fn mark_last_token(&mut self) {
        self.mark_error(self.pos.saturating_sub(1), self.pos);
    }
    fn take(&mut self) -> R<String> {
        let Some(t) = self.tokens.get(self.pos).cloned() else {
            self.mark_error(self.pos, self.pos);
            return Err("unexpected EOF".into());
        };
        self.pos += 1;
        Ok(t)
    }
    fn expect(&mut self, w: &str) -> R<()> {
        let v = self.take()?;
        if v == w {
            Ok(())
        } else {
            self.mark_last_token();
            Err(format!("expected {w}, got {v}"))
        }
    }
    fn node(&mut self, op: &str, fields: &[(&str, String)]) -> String {
        let n = format!("e{}", self.nodes.len());
        self.nodes.push(format!("node {n}"));
        self.facts.push(format!("{n} op {op}"));
        self.facts
            .extend(fields.iter().map(|(k, v)| format!("{n} {k} {v}")));
        if op=="refop" {
            if let Some(kind)=fields.iter().find(|(k,_)|*k=="binding_role").and_then(|(_,v)|self.iteration_kinds.get(v)).copied(){
                self.iteration_kinds.insert(n.clone(),kind);
            }
        }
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
    fn name(&mut self) -> R<String> {
        let n = self.take()?;
        if !n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || [
                "let", "if", "else", "true", "false", "fn", "pub", "import", "Int", "Bool",
            ]
            .contains(&n.as_str())
        {
            self.mark_last_token();
            return Err("invalid identifier".into());
        }
        Ok(n)
    }
    fn type_id(&mut self) -> R<String> {
        match self.take()?.as_str() {
            "Int" => Ok("type_int".into()),
            "Bool" => Ok("type_bool".into()),
            "Bytes" => Ok("type_bytes".into()),
            "Ref" => Ok("type_ref".into()),
            _ => { self.mark_last_token(); Err("unknown type".into()) },
        }
    }
    fn list(&mut self, items: Vec<String>) -> String {
        let mut tail = "nil_list".to_string();
        for item in items.into_iter().rev() {
            let n = format!("list{}", self.nodes.len());
            self.nodes.push(format!("node {n}"));
            self.facts.push(format!("{n} item_role {item}"));
            self.facts.push(format!("{n} next_role {tail}"));
            tail = n;
        }
        tail
    }
    fn call_node(&mut self, name: String, args: String) -> String {
        self.calls.insert(name.clone());
        let fact = self.facts.len() + 1;
        let node = self.node("call_op", &[("target_role", Self::target(&name)), ("args_role", args)]);
        if let Some(kind)=crate::collections::IterationKind::ALL.into_iter().find(|k|k.constructor()==name){
            self.iteration_kinds.insert(node.clone(),kind);
        }
        self.call_sites.push((fact, node.clone(), name));
        node
    }
    fn target(name: &str) -> String {
        if let Some((alias, member)) = name.split_once('.') {
            format!("imp_{}_{}_{}", alias.len(), alias, member)
        } else {
            format!("fn_{name}")
        }
    }
    // Complete an unresolved, exact standard-library call after all explicit
    // declarations have been parsed. This emits the very same checked graph
    // import contract as a user declaration, never a hidden host call.
    fn standard_collection_import(&mut self, name: &str) -> Option<String> {
        use super::Ty;
        let import = crate::collections::standard_import(name)?;
        let type_node = |ty| match ty {
            Ty::Int => "type_int", Ty::Bool => "type_bool",
            Ty::Bytes => "type_bytes", Ty::Ref => "type_ref",
        };
        let id = Self::target(name);
        if !self.nodes.iter().any(|n| n.starts_with("node import_op ")) {
            self.nodes.push(r#"node import_op label "package-import""#.into());
        }
        self.nodes.push(format!(r#"node {id} label "import:{name}""#));
        let mut params = Vec::new();
        for (i, ty) in import.parameters.into_iter().enumerate() {
            let node = format!("param{}", self.nodes.len());
            self.nodes.push(format!(r#"node {node} label "parameter:_arg{i}""#));
            self.facts.push(format!("{node} type_role {}", type_node(ty)));
            params.push(node);
        }
        let list = self.list(params);
        self.facts.extend([
            format!("{id} op import_op"),
            format!("{id} params_role {list}"),
            format!("{id} returns {}", type_node(import.returns)),
        ]);
        self.functions.insert(name.to_owned());
        Some(name.to_owned())
    }

    // The optional Bina production owns header grammar and returns
    // name/parameter/type token positions. Unsupported headers use stage zero.
    fn decline<T>(&mut self, reason: impl Into<String>) -> R<Option<T>> {
        if self.audit.is_some() { self.decline_reason = reason.into(); }
        Ok(None)
    }

    fn reference_fallback(&mut self, production: &'static str) -> R<()> {
        if let Some(strict) = self.audit {
            let event = super::BootstrapFallback {
                production,
                token_index: self.pos,
                token: self.peek().to_owned(),
                reason: std::mem::take(&mut self.decline_reason),
            };
            if strict {
                return Err(format!("strict bootstrap: reference {production} at token {} ({:?}): {}",
                    event.token_index, event.token, event.reason));
            }
            if production == "signature" {
                self.report.reference_signatures += 1;
            } else {
                self.report.reference_expressions += 1;
            }
            self.report.fallbacks.push(event);
        }
        Ok(())
    }

    fn bina_signature(&mut self) -> R<Option<(usize, Vec<(String, String)>, String)>> {
        use super::{Bytes, Val};
        let Some((program, true)) = self.arithmetic else { return self.decline("signature production unavailable") };
        if !program.exports().iter().any(|f| f.name == "parse_signature") {
            return self.decline("signature export unavailable");
        }
        let mut encoded = Vec::new();
        for token in &self.tokens[self.pos..] {
            let c = match token.as_str() {
                "{" => break,
                "pub" => b'P', "fn" => b'N',
                "(" | ")" | ":" | "," => token.as_bytes()[0],
                "->" => b'R',
                "Int" | "Bool" | "Bytes" | "Ref" => b'Y',
                t if t.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    && !matches!(t, "let" | "if" | "else" | "true" | "false" | "import") => b'V',
                _ => return self.decline(format!("unsupported signature token: {token}")),
            };
            encoded.push(c);
            if encoded.len() > 104 { return self.decline("signature token budget"); }
        }
        if encoded.is_empty() || self.tokens.get(self.pos + encoded.len()).map(String::as_str) != Some("{") {
            return self.decline("missing function body boundary");
        }
        let ast = match program.call_export("parse_signature", &[Val::Bytes(Bytes::new(&encoded)?)])? {
            Val::Bytes(value) => value.as_slice().to_vec(),
            _ => return Err("signature production must return Bytes".into()),
        };
        if ast.is_empty() { return self.decline("signature production declined"); }
        let names: Vec<_> = encoded.iter().enumerate().filter_map(|(i, &c)| (c == b'V').then_some(i)).collect();
        let types: Vec<_> = encoded.iter().enumerate().filter_map(|(i, &c)| (c == b'Y').then_some(i)).collect();
        if names.is_empty() || names.len() != types.len() || ast.len() != 2 * names.len()
            || names.len() > 25 || usize::from(ast[0]) != names[0]
            || usize::from(*ast.last().unwrap()) != *types.last().unwrap()
        {
            return Err("invalid signature AST size".into());
        }
        let mut seen = BTreeSet::new();
        let mut params = Vec::new();
        let type_id = |i: usize| -> R<String> {
            match self.tokens.get(self.pos + i).map(String::as_str) {
                Some("Int") => Ok("type_int".into()),
                Some("Bool") => Ok("type_bool".into()),
                Some("Bytes") => Ok("type_bytes".into()),
                Some("Ref") => Ok("type_ref".into()),
                _ => Err("invalid signature AST type".into()),
            }
        };
        for pair in ast[1..ast.len()-1].chunks_exact(2) {
            let n = usize::from(pair[0]);
            let t = usize::from(pair[1]);
            if !names[1..].contains(&n) || !types[..types.len()-1].contains(&t)
                || !seen.insert(n) || !seen.insert(t) || t != n + 2
            {
                return Err("invalid signature AST parameter".into());
            }
            params.push((self.tokens[self.pos+n].clone(), type_id(t)?));
        }
        Ok(Some((encoded.len(), params, type_id(*types.last().unwrap())?)))
    }
    fn function(&mut self) -> R<()> {
        let signature_start = self.pos;
        let signature = self.bina_signature()?;
        if signature.is_some() {
            if self.audit.is_some() { self.report.bina_signatures += 1; }
        } else {
            self.reference_fallback("signature")?;
        }
        let public = self.peek() == "pub";
        if public {
            self.take()?;
        }
        let imported = self.peek() == "import";
        if imported {
            if public {
                return Err("import cannot be public".into());
            }
            self.take()?;
        } else {
            self.expect("fn")?;
        }
        let mut name = self.name()?;
        if matches!(
            name.as_str(),
            "bytes" | "byte_len" | "byte_at" | "byte_concat" | "byte_push" | "byte_slice"
        ) {
            return Err("reserved byte intrinsic name".into());
        }
        if !imported && name=="assert" {return Err("reserved assertion intrinsic name".into());}
        if imported {
            self.expect(".")?;
            name.push('.');
            name.push_str(&self.name()?);
        }

        if self.resolve_global(&name)?.is_some() {
            return Err(format!("duplicate function {name}"));
        }
        // Keep a canonical table for diagnostics and serialization.
        // This is not the semantic duplicate-name decision.
        self.functions.insert(name.clone());
        let id = if name == "main" {
            "main".into()
        } else {
            Self::target(&name)
        };
        if imported {
            if !self.nodes.iter().any(|n| n.starts_with("node import_op ")) {
                self.nodes
                    .push("node import_op label \"package-import\"".into());
            }
            self.nodes
                .push(format!("node {id} label \"import:{name}\""));
        } else if name != "main" {
            self.nodes
                .push(format!("node {id} label \"function:{name}\""));
        }
        if public {
            if name == "main" {
                return Err("main is not exportable".into());
            }
            if !self
                .nodes
                .iter()
                .any(|n| n.starts_with("node export_role "))
            {
                self.nodes
                    .push("node export_role label \"package-export\"".into());
                self.nodes
                    .push("node export_yes label \"package-public\"".into());
            }
            self.facts.push(format!("{id} export_role export_yes"));
        }
        let mut params = vec![];
        let mut parsed_return = None;
        if let Some((consumed, declared, ret)) = signature {
            for (name, ty) in declared {
                if self.resolve_local(&name)?.is_some() {
                    return Err("duplicate parameter".into());
                }
                let n = format!("param{}", self.nodes.len());
                self.nodes.push(format!("node {n} label \"parameter:{name}\""));
                self.facts.push(format!("{n} type_role {ty}"));
                self.bindings.push((name, n.clone()));
                params.push(n);
            }
            self.pos = signature_start + consumed;
            parsed_return = Some(ret);
        } else {
        self.expect("(")?;
        while self.peek() != ")" {
            if params.len() >= 32 {
                return Err("parameter limit".into());
            }
            let name = self.name()?;
            if self.resolve_local(&name)?.is_some() {
                return Err("duplicate parameter".into());
            }
            self.expect(":")?;
            let ty = self.type_id()?;
            let n = format!("param{}", self.nodes.len());
            self.nodes
                .push(format!("node {n} label \"parameter:{name}\""));
            self.facts.push(format!("{n} type_role {ty}"));
            self.bindings.push((name, n.clone()));
            params.push(n);
            if self.peek() == ")" {
                break;
            }
            self.expect(",")?;
        }
        self.expect(")")?;
        }
        if id == "main" && !params.is_empty() {
            return Err("main must have no parameters".into());
        }
        let list = self.list(params);
        let ty = if let Some(ty) = parsed_return { ty } else {
            self.expect("->")?;
            self.type_id()?
        };
        if imported {
            self.expect(";")?;
            self.bindings.clear();
            self.facts.extend([
                format!("{id} op import_op"),
                format!("{id} params_role {list}"),
                format!("{id} returns {ty}"),
            ]);
            return Ok(());
        }
        self.expect("{")?;
        let body = self.expr(0)?;
        self.expect("}")?;
        self.bindings.clear();
        self.facts.extend([
            format!("{id} op function_op"),
            format!("{id} params_role {list}"),
            format!("{id} returns {ty}"),
            format!("{id} body {body}"),
        ]);
        Ok(())
    }
    fn expr(&mut self, min: u8) -> R<String> {
        if self.depth >= 100 {
            return Err("syntax depth exceeded".into());
        }
        self.depth += 1;
        let start = self.pos;
        let result = self.inner(min);
        self.depth -= 1;
        if let Ok(node) = &result {
            if let Some(trace) = self.trace.as_deref_mut() {
                // Keep the first (innermost) expression range for this node.
                trace.nodes.entry(node.clone()).or_insert((start, self.pos));
            }
        } else {
            self.mark_error(start, self.pos);
        }
        result
    }
    // A narrow optional production. The host selects a bounded token window
    // and validates the returned AST; only Bina chooses its tree structure.
    fn arithmetic_expr(&mut self) -> R<Option<String>> {
        use super::{Bytes, Val};
        let Some((program, general)) = self.arithmetic else { return self.decline("expression production unavailable") };
        let exports = program.exports();
        let stream_grammar = general && exports.iter().any(|f| f.name == "parse_expression_v6");
        // v6 owns one whole outer expression. Its explicit frame depth is
        // bounded independently of the total number of tokens.
        if stream_grammar && self.depth != 1 {
            return self.decline("stream parser needs an outer expression");
        }
        let loop_grammar = stream_grammar || (general && exports.iter().any(|f| f.name == "parse_expression_v5"));
        let long_grammar = loop_grammar || (general && exports.iter().any(|f| f.name == "parse_expression_v4"));
        let byte_grammar = long_grammar || (general && exports.iter().any(|f| f.name == "parse_expression_v3"));
        let wide = byte_grammar || (general && exports.iter().any(|f| f.name == "parse_expression_v2"));
        let limit = if stream_grammar { 4096 } else if long_grammar { 63 } else if wide { 31 } else { 15 };
        let mut encoded = Vec::new();
        let mut depth = 0usize;
        let declaration = stream_grammar || general && (self.peek() == "let" || (loop_grammar && self.peek() == "while"
            && self.tokens.get(self.pos+2).is_some_and(|t| t == ":")));
        let conditional = general && (self.peek() == "if" || declaration);
        let mut braces = 0usize;
        for (offset, token) in self.tokens[self.pos..].iter().enumerate() {
            let code = match token.as_str() {
                ")" if depth == 0 && braces == 0 => break,
                "}" if conditional && braces > 0 => { braces -= 1; b'}' }
                "{" if conditional => { braces += 1; b'{' }
                "if" if conditional => b'I',
                "else" if conditional => b'E',
                "let" if declaration => b'D',
                "while" if loop_grammar && declaration
                    && self.tokens.get(self.pos+offset+2).is_some_and(|t| t == ":") => b'J',
                ":" | "=" | ";" if declaration => token.as_bytes()[0],
                "Int" | "Bool" | "Bytes" | "Ref" if declaration
                    && offset > 0 && self.tokens[self.pos + offset - 1] == ":" => b'Y',
                "}" | "{" | ";" | "," if depth == 0 && braces == 0 => break,
                "(" => { depth += 1; b'(' }
                ")" if depth > 0 => { depth -= 1; b')' }
                ")" => return self.decline("unbalanced parentheses"),
                "+" | "-" | "*" => token.as_bytes()[0],
                "||" if general => b'o',
                "&&" if general => b'a',
                "==" if general => b'e',
                "!=" if general => b'n',
                "<" if general => b'l',
                "<=" if general => b'q',
                ">" if general => b'g',
                ">=" if general => b'h',
                "true" if general => b'T',
                "false" if general => b'F',
                "," if general && depth > 0 => b',',
                "bytes" if byte_grammar && self.tokens.get(self.pos + offset + 1).is_some_and(|t| t == "(") => b'B',
                "byte_slice" if loop_grammar && self.tokens.get(self.pos + offset + 1).is_some_and(|t| t == "(") => b'C',
                "byte_len" if byte_grammar && self.tokens.get(self.pos + offset + 1).is_some_and(|t| t == "(") => b'U',
                "byte_at" | "byte_concat" | "byte_push" if byte_grammar && self.tokens.get(self.pos + offset + 1).is_some_and(|t| t == "(") => b'W',
                t if byte_grammar && offset >= 2 && self.tokens[self.pos + offset - 2] == "bytes"
                    && self.tokens[self.pos + offset - 1] == "(" && t.starts_with("0x") => b'H',
                t if general
                    && !matches!(t, "let" | "if" | "else" | "bytes" | "byte_len" | "byte_at" | "byte_concat" | "byte_push" | "byte_slice")
                    && t.as_bytes().first().is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
                    && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && self.tokens.get(self.pos + offset + 1).is_some_and(|t| t == "(") => b'C',
                t if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit())
                    && (general || t.parse::<i64>().is_ok()) => b'L',
                t if declaration && t.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    && !matches!(t, "fn" | "main" | "Int" | "Bool") => b'V',
                t if general && self.bindings.iter().any(|(name, _)| name == t) => b'V',
                _ => return self.decline(format!("unsupported expression token: {token}")),
            };
            encoded.push(code);
            if encoded.len() > limit {
                return self.decline("expression token budget");
            }
        }
        if encoded.is_empty() || depth != 0 || braces != 0 {
            return self.decline("empty or unbalanced expression window");
        }
        if !stream_grammar && self.depth + encoded.len() >= 100 {
            return self.decline("syntax depth budget");
        }
        let ast = if stream_grammar {
            super::stream::parse(program, &encoded)?
        } else {
            let export = if loop_grammar { "parse_expression_v5" } else if long_grammar { "parse_expression_v4" } else if byte_grammar { "parse_expression_v3" } else if wide { "parse_expression_v2" } else if general { "parse_expression" } else { "parse_arithmetic" };
            let raw = match program.call_export(export, &[Val::Bytes(Bytes::new(&encoded)?)]) {
                Ok(Val::Bytes(value)) => value.as_slice().to_vec(),
                Ok(_) => return Err("arithmetic production must return Bytes".into()),
                // The VM's unchanged limits can still reject a complex window.
                // Preserve reference behavior for this explicitly bounded case.
                Err(e) if wide && e == "call budget exceeded" => return self.decline("VM call budget"),
                Err(e) => return Err(e),
            };
            if wide {
                if raw.len() % 2 != 0 { return Err("invalid expression AST record width".into()); }
                raw.chunks_exact(2).map(|r| (r[0], usize::from(r[1]))).collect()
            } else {
                raw.into_iter().map(|i| {
                    let (kind, offset) = if general {
                        match i {
                            16..=30 => (1, 16), 32..=46 => (2, 32),
                            48..=62 => (3, 48), 64..=78 => (4, 64),
                            128..=255 => (5, 128), _ => (0, 0),
                        }
                    } else { (0, 0) };
                    (kind, usize::from(i-offset))
                }).collect()
            }
        };
        // Empty means unsupported/invalid; preserve stage-zero diagnostics.
        if ast.is_empty() {
            return self.decline("expression production declined");
        }
        let expected = encoded.iter().filter(|&&c| !matches!(c, b'(' | b')' | b'{' | b'}')).count();
        let calls = encoded.iter().filter(|&&c| c == b'C').count();
        if ast.len() > expected + calls || (!general && ast.len() != expected) {
            return Err("invalid arithmetic AST size".into());
        }
        let mut used = BTreeSet::new();
        let mut stack = Vec::new();
        // (callee token, base stack length, current argument base).
        let mut frames: Vec<(usize, usize, usize)> = Vec::new();
        let mut started = BTreeSet::new();
        let mut scopes: Vec<(usize, usize, String, String, usize)> = Vec::new();
        let mut separator = None;
        let mut byte_separator = None;
        for (kind, index) in ast {
            if byte_separator.is_some() && (kind != 0 || encoded.get(index) != Some(&b'W')) {
                return Err("invalid byte intrinsic AST separator".into());
            }
            if kind > (if byte_grammar { 6 } else { 5 }) || index >= encoded.len() {
                return Err("invalid expression AST record".into());
            }
            if kind == 3 && declaration {
                let i = index;
                let sep = separator.take().ok_or("missing let AST separator")?;
                if !(encoded.get(i..i+5) == Some(b"DV:Y=".as_slice())
                    || (loop_grammar && encoded.get(i..i+5) == Some(b"JV:Y=".as_slice())))
                    || sep <= i + 5 || (!stream_grammar && !frames.is_empty()) || !started.insert(i)
                    || !(i+1..i+5).all(|j| used.insert(j))
                    || stack.len() <= scopes.last().map_or(0, |scope| scope.1)
                    || stack.len() <= frames.last().map_or(0, |frame| frame.2)
                {
                    return Err("invalid let AST start".into());
                }
                let name = self.tokens[self.pos + i + 1].clone();
                let ty = match self.tokens[self.pos + i + 3].as_str() {
                    "Int" => "type_int", "Bool" => "type_bool", "Bytes" => "type_bytes", "Ref" => "type_ref",
                    _ => { self.mark_last_token(); return Err("unknown variable type".into()); },
                };
                let init = stack.pop().ok_or("missing let AST initializer")?;
                let binding = format!("binding{}", self.nodes.len());
                self.nodes.push(format!("node {binding} label \"variable:{name}\""));
                self.facts.push(format!("{binding} type_role {ty}"));
                if encoded[i]==b'D' && ty=="type_ref" {
                    if let Some(kind)=self.iteration_kinds.get(&init).copied(){self.iteration_kinds.insert(binding.clone(),kind);}
                }
                self.bindings.push((name, binding.clone()));
                scopes.push((i, stack.len(), binding, init, frames.len()));
                continue;
            }
            if separator.is_some() { return Err("invalid let AST separator".into()); }
            if kind == 1 && general {
                let i = index;
                if encoded.get(i) != Some(&b'C') || encoded.get(i + 1) != Some(&b'(')
                    || !started.insert(i) {
                    return Err("invalid call AST start".into());
                }
                frames.push((i, stack.len(), stack.len()));
                continue;
            }
            if kind == 2 && general {
                let i = index;
                let (_, _, arg_base) = frames.last_mut().ok_or("separator outside call AST")?;
                if encoded.get(i) != Some(&b',') || !used.insert(i) || stack.len() != *arg_base + 1 {
                    return Err("invalid call AST separator".into());
                }
                *arg_base = stack.len();
                continue;
            }
            if kind == 4 && general {
                let i = index;
                if scopes.last().is_some_and(|scope| scope.4 >= frames.len()) {
                    return Err("call ends inside binding AST".into());
                }
                let (callee, base, arg_base) = frames.pop().ok_or("missing call AST start")?;
                if stack.len().saturating_sub(base) > 32 {
                    return Err("argument limit".into());
                }
                if i != callee || !used.insert(i) || !(arg_base..=arg_base + 1).contains(&stack.len()) {
                    return Err("invalid call AST end".into());
                }
                let name = self.tokens[self.pos + i].clone();
                if name == "main" { return Err("main is not callable".into()); }
                // Slices use the ordinary call grammar, but have a dedicated graph node.
                if name=="assert" {
                    if self.audit==Some(true) {return Err("strict Bina frontend does not support assert yet".into());}
                    if stack.len()!=base+2 {return Err("assert requires exactly two arguments".into());}
                    let mut args=stack.split_off(base);
                    let message=args.pop().unwrap();
                    let condition=args.pop().unwrap();
                    stack.push(self.node("assert_op",&[("left",condition),("right",message)]));
                    continue;
                }
                if name == "byte_slice" {
                    if stack.len() != base + 3 || arg_base != base + 2 {
                        return Err("invalid byte_slice AST arguments".into());
                    }
                    let mut args = stack.split_off(base);
                    let end = args.pop().unwrap();
                    let start = args.pop().unwrap();
                    let value = args.pop().unwrap();
                    stack.push(self.node("byte_slice_op", &[("left", value), ("slice_start", start), ("slice_end", end)]));
                    continue;
                }
                let args = self.list(stack.split_off(base));
                stack.push(self.call_node(name, args));
                continue;
            }
            if kind == 6 && byte_grammar {
                if encoded.get(index..index+4) != Some(b"B(H)".as_slice())
                    || !used.insert(index) || !used.insert(index+2) {
                    return Err("invalid byte literal AST".into());
                }
                let hex = self.tokens[self.pos + index + 2].strip_prefix("0x").ok_or("expected hexadecimal byte literal")?.to_owned();
                Bytes::from_hex(&hex)?;
                stack.push(self.literal(&format!("hex_{hex}"), "bytes_lit"));
                continue;
            }
            let signed = kind == 5 && general;
            if kind != 0 && !signed { return Err("invalid expression AST kind".into()); }
            let Some(&code) = encoded.get(index) else {
                return Err("invalid arithmetic AST index".into());
            };
            if !used.insert(index) {
                return Err("duplicate arithmetic AST index".into());
            }
            if signed {
                if code != b'-' || encoded.get(index + 1) != Some(&b'L')
                    || !used.insert(index + 1) {
                    return Err("invalid signed AST literal".into());
                }
                let literal = format!("-{}", self.tokens[self.pos + index + 1])
                    .parse::<i64>().map_err(|_| "expected signed i64")?.to_string();
                stack.push(self.literal(&literal, "int"));
                continue;
            }
            match code {
                b',' if byte_grammar => { byte_separator = Some(index); }
                b'U' if byte_grammar => {
                    if frames.last().is_some_and(|(_, _, base)| stack.len() <= *base) {
                        return Err("invalid byte intrinsic AST operand".into());
                    }
                    let value = stack.pop().ok_or("invalid byte intrinsic AST operand")?;
                    stack.push(self.node("byte_len_op", &[("left", value)]));
                }
                b'W' if byte_grammar => {
                    let sep = byte_separator.take().ok_or("missing byte intrinsic AST separator")?;
                    if sep <= index+2 || frames.last().is_some_and(|(_, _, base)| stack.len() < base+2) {
                        return Err("invalid byte intrinsic AST operand".into());
                    }
                    let right = stack.pop().ok_or("invalid byte intrinsic AST operand")?;
                    let left = stack.pop().ok_or("invalid byte intrinsic AST operand")?;
                    let op = format!("{}_op", self.tokens[self.pos + index]);
                    stack.push(self.node(&op, &[("left", left), ("right", right)]));
                }
                b';' if declaration => { separator = Some(index); }
                b'D' | b'J' if declaration => {
                    let (i, base, binding, init, calls_at_entry) = scopes.pop().ok_or("missing let AST start")?;
                    let arity = if code == b'J' && loop_grammar { 2 } else { 1 };
                    if i != index || stack.len() != base + arity || frames.len() != calls_at_entry {
                        return Err("invalid binding AST end".into());
                    }
                    self.bindings.pop();
                    let body = stack.pop().ok_or("missing binding AST body")?;
                    if code == b'J' {
                        let condition = stack.pop().ok_or("missing loop AST condition")?;
                        stack.push(self.node("whileop", &[("binding_role", binding), ("init_role", init), ("condition", condition), ("body", body)]));
                    } else {
                        stack.push(self.node("letop", &[("binding_role", binding), ("init_role", init), ("body", body)]));
                    }
                }
                // Else is a consumed syntax token; the conditional root
                // consumes condition, then and else values in postfix order.
                b'E' if conditional => {}
                b'I' if conditional => {
                    if frames.last().is_some_and(|(_, _, base)| stack.len() < base + 3) {
                        return Err("invalid conditional AST operand".into());
                    }
                    let no = stack.pop().ok_or("invalid conditional AST stack")?;
                    let yes = stack.pop().ok_or("invalid conditional AST stack")?;
                    let cond = stack.pop().ok_or("invalid conditional AST stack")?;
                    stack.push(self.node("ifop", &[("condition", cond), ("then_role", yes), ("else_role", no)]));
                }
                b'T' | b'F' if general => {
                    stack.push(self.literal(if code == b'T' { "true" } else { "false" }, "bool"));
                }
                b'V' if general => {
                    let name = self.tokens[self.pos + index].clone();
                    let binding = self.resolve_local(&name)?
                        .ok_or_else(|| format!("unknown variable {name}"))?;
                    stack.push(self.node("refop", &[("binding_role", binding)]));
                }
                b'L' => {
                    let literal = self.tokens[self.pos + index].parse::<i64>()
                        .map_err(|_| format!("unknown variable {}", self.tokens[self.pos + index]))?.to_string();
                    stack.push(self.literal(&literal, "int"));
                }
                b'+' | b'-' | b'*' | b'o' | b'a' | b'e' | b'n' | b'l' | b'q' | b'g' | b'h' => {
                    if frames.last().is_some_and(|(_, _, base)| stack.len() < base + 2) {
                        return Err("invalid call AST operand".into());
                    }
                    let right = stack.pop().ok_or("invalid arithmetic AST stack")?;
                    let left = stack.pop().ok_or("invalid arithmetic AST stack")?;
                    let op = match code {
                        b'+' => "add", b'-' => "sub", b'*' => "mul",
                        b'o' => "or", b'a' => "and", b'e' => "eq", b'n' => "ne",
                        b'l' => "lt", b'q' => "le", b'g' => "gt", b'h' => "ge",
                        _ => unreachable!(),
                    };
                    stack.push(self.node(op, &[("left", left), ("right", right)]));
                }
                _ => return Err("invalid arithmetic AST token".into()),
            }
        }
        if stack.len() != 1 || used.len() != expected || !frames.is_empty() || !scopes.is_empty() || separator.is_some() || byte_separator.is_some() {
            return Err("invalid arithmetic AST root".into());
        }
        self.pos += encoded.len();
        Ok(stack.pop())
    }
    // The ordinary parser is recursive; keep fold-specific locals out of
    // every expression's stack frame (including old deeply nested sources).
    #[inline(never)]
    fn array_iteration(&mut self) -> R<String> {
        Ok({
        if self.audit==Some(true) { return Err("strict Bina frontend does not support array fold".into()); }
        let item_name=self.take()?;
        self.expect("in")?;
        let source_name=self.take()?;
        let source_binding=self.resolve_local(&source_name)?.ok_or("iteration requires a local fixed Array or Vec")?;
        let kind=self.iteration_kinds.get(&source_binding).copied().ok_or("iteration requires a local fixed Array or Vec from its exact constructor (not unknown Ref)")?;
        let source=self.node("refop",&[("binding_role",source_binding)]);
        let valid_name=|name:&str| !name.is_empty() && !name.as_bytes()[0].is_ascii_digit() &&
            name.chars().all(|c|c.is_ascii_alphanumeric()||c=='_') &&
            !["let","if","else","true","false","fn","main","Int","Bool","Bytes","Ref"].contains(&name);
        if !valid_name(&item_name) {
            return Err("invalid array iteration item binding".into());
        }
        if self.peek()=="{" {
            self.expect("{")?;
            let item=format!("binding{}",self.nodes.len());
            self.nodes.push(format!(r#"node {item} label "variable:{item_name}""#));
            self.facts.push(format!("{item} type_role type_int"));
            // Graph-owned internal lexical identities; no names exist in
            // the source scope for the count or discarded scalar.
            let count=format!("binding{}",self.nodes.len());
            self.nodes.push(format!("node {count}"));
            self.facts.push(format!("{count} type_role type_int"));
            let discard=format!("binding{}",self.nodes.len());
            self.nodes.push(format!("node {discard}"));
            self.bindings.push((item_name,item.clone()));
            let body=self.expr(0);
            self.bindings.pop();
            let body=body?; self.expect("}")?;
            self.calls.insert(kind.len().into()); self.calls.insert(kind.get().into());
            self.node("array_foreach_op",&[
                ("item_role",item),("binding_role",count),("fold_discard",discard),
                ("fold_len",Self::target(kind.len())),("fold_get",Self::target(kind.get())),
                ("fold_source",source),("body",body),
            ])
        } else {
            self.expect("with")?;
            let acc_name=self.take()?;
            if item_name==acc_name || !valid_name(&acc_name) {
                return Err("invalid or duplicate array fold binding".into());
            }
            self.expect(":")?;
            let ty=match self.take()?.as_str(){
                "Int"=>"type_int","Bool"=>"type_bool","Bytes"=>"type_bytes",
                _=>return Err("array fold accumulator must be Int, Bool or Bytes".into()),
            };
            self.expect("=")?;
            let init=self.expr(0)?;
            self.expect("{")?; self.expect("next")?; self.expect(":")?;
            let item=format!("binding{}",self.nodes.len());
            self.nodes.push(format!(r#"node {item} label "variable:{item_name}""#));
            self.facts.push(format!("{item} type_role type_int"));
            let acc=format!("binding{}",self.nodes.len());
            self.nodes.push(format!(r#"node {acc} label "variable:{acc_name}""#));
            self.facts.push(format!("{acc} type_role {ty}"));
            self.bindings.push((item_name,item.clone()));
            self.bindings.push((acc_name,acc.clone()));
            let step=self.expr(0);
            self.bindings.pop(); self.bindings.pop();
            let step=step?; self.expect("}")?;
            self.calls.insert(kind.len().into()); self.calls.insert(kind.get().into());
            self.node("array_fold_op",&[
                ("item_role",item),("binding_role",acc),("fold_len",Self::target(kind.len())),
                ("fold_get",Self::target(kind.get())),("fold_source",source),
                ("init_role",init),("body",step),
            ])
        }
        })
    }
    // A sequence of lexical bindings is not a recursive parser workload.
    // Keep the original graph order, lexical visibility, trace ranges and
    // logical syntax-depth budget while storing pending bindings explicitly.
    fn let_prefix(&mut self) -> R<(String, String)> {
        let name = self.take()?;
        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || [
                "let", "if", "else", "true", "false", "fn", "main", "Int", "Bool",
            ]
            .contains(&name.as_str())
        {
            self.mark_last_token();
            return Err("invalid variable name".into());
        }
        // Limited constructor sugar only: let v=vec.new().
        // The existing lowerer still verifies the actual initializer
        // is Ref and the host still verifies the collection kind.
        let ty = if self.peek() == "=" {
            let constructor = self.tokens.get(self.pos+1..self.pos+5).and_then(|tokens| {
                if tokens[1] == "." && tokens[2] == "new" && tokens[3] == "(" {
                    crate::collections::standard_import(&format!("{}.new", tokens[0]))
                } else { None }
            });
            if constructor.as_ref().is_some_and(|import| import.returns == super::Ty::Ref) {
                "type_ref"
            } else {
                self.mark_last_token();
                return Err("omitting a let type is only supported for a direct standard collection constructor".into());
            }
        } else {
            self.expect(":")?;
            match self.take()?.as_str() {
                "Int" => "type_int", "Bool" => "type_bool",
                "Bytes" => "type_bytes", "Ref" => "type_ref",
                _ => { self.mark_last_token(); return Err("unknown variable type".into()); },
            }
        };
        self.expect("=")?;
        let init = self.expr(0)?;
        self.expect(";")?;
        let binding = format!("binding{}", self.nodes.len());
        self.nodes
            .push(format!("node {binding} label \"variable:{name}\""));
        self.facts.push(format!("{binding} type_role {ty}"));
        if ty=="type_ref" {
            if let Some(kind)=self.iteration_kinds.get(&init).copied(){self.iteration_kinds.insert(binding.clone(),kind);}
        }
        self.bindings.push((name, binding.clone()));
        Ok((binding, init))
    }
    fn let_chain(&mut self, start: usize) -> R<String> {
        let base_depth = self.depth;
        let base_bindings = self.bindings.len();
        let mut frames = Vec::new();
        let mut current = start;
        let result = (|| -> R<String> {
            loop {
                let (binding, init) = self.let_prefix()?;
                frames.push((current, binding, init));
                if self.peek() != "let" {
                    return self.expr(0);
                }
                // Same budget and optional-production dispatch as expr(0).
                if self.depth >= 100 {
                    return Err("syntax depth exceeded".into());
                }
                self.depth += 1;
                current = self.pos;
                if let Some(root) = self.arithmetic_expr()? {
                    if self.audit.is_some() { self.report.bina_expressions += 1; }
                    if let Some(trace) = self.trace.as_deref_mut() {
                        trace.nodes.entry(root.clone()).or_insert((current, self.pos));
                    }
                    return Ok(root);
                }
                self.reference_fallback("expression")?;
                self.take()?;
            }
        })();
        self.depth = base_depth;
        self.bindings.truncate(base_bindings);
        let mut body = match result {
            Ok(body) => body,
            Err(error) => {
                self.mark_error(current, self.pos);
                return Err(error);
            }
        };
        for (start, binding, init) in frames.into_iter().rev() {
            body = self.node("letop", &[("binding_role", binding), ("init_role", init), ("body", body)]);
            if let Some(trace) = self.trace.as_deref_mut() {
                trace.nodes.entry(body.clone()).or_insert((start, self.pos));
            }
        }
        Ok(body)
    }
    fn inner(&mut self, min: u8) -> R<String> {
        if min == 0 {
            if let Some(root) = self.arithmetic_expr()? {
                if self.audit.is_some() { self.report.bina_expressions += 1; }
                return Ok(root);
            }
        } else if self.audit.is_some() {
            self.decline_reason = "reference precedence recursion".into();
        }
        self.reference_fallback("expression")?;
        let start = self.pos;
        let t = self.take()?;
        let mut a = match t.as_str() {
            "(" => {
                let n = self.expr(0)?;
                self.expect(")")?;
                n
            }
            "let" => self.let_chain(start)?,
            "for" if self.tokens.get(self.pos+1).is_some_and(|t| t=="in") => self.array_iteration()?,
            "while" if self.tokens.get(self.pos + 1).is_some_and(|t| t == ":")
                || (self.peek()=="(" && self.tokens.get(self.pos + 2).is_some_and(|t| t==":")) => {
                let parenthesized=self.peek()=="(";
                if parenthesized {self.expect("(")?;}
                let name = self.take()?;
                if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    || [
                        "let", "if", "else", "true", "false", "fn", "main", "Int", "Bool",
                    ]
                    .contains(&name.as_str())
                {
                    self.mark_last_token();
                    return Err("invalid variable name".into());
                }
                self.expect(":")?;
                let ty = match self.take()?.as_str() {
                    "Int" => "type_int",
                    "Bool" => "type_bool",
                    "Bytes" => "type_bytes", "Ref" => "type_ref",
                    _ => { self.mark_last_token(); return Err("unknown variable type".into()); },
                };
                self.expect("=")?;
                let init = self.expr(0)?;
                self.expect(";")?;
                let binding = format!("binding{}", self.nodes.len());
                self.nodes
                    .push(format!("node {binding} label \"variable:{name}\""));
                self.facts.push(format!("{binding} type_role {ty}"));
                self.bindings.push((name, binding.clone()));
                let parts = (|| -> R<(String, String)> {
                    let condition = self.expr(0)?;
                    if parenthesized {self.expect(")")?;}
                    self.expect("{")?;
                    // Optional explicit next-state label; same expression and graph.
                    if self.peek()=="next" && self.tokens.get(self.pos+1).is_some_and(|t|t==":") {
                        self.expect("next")?; self.expect(":")?;
                    }
                    let step = self.expr(0)?;
                    self.expect("}")?;
                    Ok((condition, step))
                })();
                self.bindings.pop();
                let (condition, step) = parts?;
                self.node(
                    "whileop",
                    &[
                        ("binding_role", binding),
                        ("init_role", init),
                        ("condition", condition),
                        ("body", step),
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
            "-" if !self.peek().is_empty() && self.peek().bytes().all(|b| b.is_ascii_digit()) => {
                // Preserve the historical signed literal and its canonical graph,
                // including i64::MIN (whose magnitude is not a positive i64).
                let n = self.take()?;
                let v = format!("-{n}");
                let parsed = v.parse::<i64>().map_err(|_| "expected signed i64")?;
                self.literal(&parsed.to_string(), "int")
            }
            "-" | "!" | "~" if matches!(self.peek(), "" | ")" | "}" | ";" | ",") => {
                self.mark_last_token();
                return Err(format!("expected operand after {t}"));
            }
            "-" => {
                let zero = self.literal("0", "int");
                let operand = self.expr(11)?;
                self.node("sub", &[("left", zero), ("right", operand)])
            }
            "~" => {
                let operand = self.expr(11)?;
                let all = self.literal("-1", "int");
                self.node("bit_xor", &[("left", operand), ("right", all)])
            }
            "!" => {
                let operand = self.expr(11)?;
                let no = self.literal("false", "bool");
                self.node("eq", &[("left", operand), ("right", no)])
            }
            "bytes" if self.peek() == "(" => {
                self.expect("(")?;
                let token = self.take()?;
                let hex = token
                    .strip_prefix("0x")
                    .ok_or("expected hexadecimal byte literal")?;
                super::Bytes::from_hex(hex)?;
                self.expect(")")?;
                self.literal(&format!("hex_{hex}"), "bytes_lit")
            }
            "assert" if self.peek()=="(" => {
                if self.audit==Some(true) {return Err("strict Bina frontend does not support assert yet".into());}
                self.expect("(")?;
                let condition=self.expr(0)?;
                self.expect(",")?;
                let message=self.expr(0)?;
                self.expect(")")?;
                self.node("assert_op",&[("left",condition),("right",message)])
            }
            "byte_len" if self.peek() == "(" => {
                self.expect("(")?;
                let value = self.expr(0)?;
                self.expect(")")?;
                self.node("byte_len_op", &[("left", value)])
            }
            "byte_slice" if self.peek() == "(" => {
                self.expect("(")?;
                let value = self.expr(0)?;
                self.expect(",")?;
                let start = self.expr(0)?;
                self.expect(",")?;
                let end = self.expr(0)?;
                self.expect(")")?;
                self.node("byte_slice_op", &[("left", value), ("slice_start", start), ("slice_end", end)])
            }
            "byte_at" | "byte_concat" | "byte_push" if self.peek() == "(" => {
                self.expect("(")?;
                let value = self.expr(0)?;
                self.expect(",")?;
                let index = self.expr(0)?;
                self.expect(")")?;
                self.node(&format!("{t}_op"), &[("left", value), ("right", index)])
            }
            _ if matches!(self.peek(), "(" | ".") => {
                let mut t = t;
                if self.peek() == "." {
                    self.take()?;
                    t.push('.');
                    t.push_str(&self.name()?);
                }
                if t == "main" {
                    return Err("main is not callable".into());
                }

                self.expect("(")?;
                let mut args = vec![];
                while self.peek() != ")" {
                    if args.len() >= 32 {
                        return Err("argument limit".into());
                    }
                    args.push(self.expr(0)?);
                    if self.peek() == ")" {
                        break;
                    }
                    self.expect(",")?;
                }
                self.expect(")")?;
                let args = self.list(args);
                self.call_node(t, args)
            }
            _ => {
                if let Ok(parsed) = t.parse::<i64>() {
                    self.literal(&parsed.to_string(), "int")
                } else {
                    let Some(binding) = self.resolve_local(&t)? else {
                        self.mark_last_token();
                        return Err(format!("unknown variable {t}"));
                    };
                    self.node("refop", &[("binding_role", binding)])
                }
            }
        };
        if let Some(trace) = self.trace.as_deref_mut() {
            trace.nodes.entry(a.clone()).or_insert((start, self.pos));
        }
        loop {
            let Some((prec, op)) = self.operator()? else {
                break;
            };
            if prec < min {
                break;
            }
            self.take()?;
            let b = self.expr(prec + 1)?;
            a = self.node(op, &[("left", a), ("right", b)]);
            if let Some(trace) = self.trace.as_deref_mut() {
                trace.nodes.entry(a.clone()).or_insert((start, self.pos));
            }
        }
        Ok(a)
    }
}
fn reference_predicate(name: &str, a: char, b: Option<char>) -> R<bool> {
    Ok(match name {
        "word" => a.is_ascii_alphanumeric() || a == '_',
        "whitespace" => a.is_whitespace(),
        "single" => "(){}+-*/%!:=;,<>.&|^~".contains(a),
        "pair" => b.is_some_and(|b| {
            (matches!(a, '=' | '!' | '<' | '>') && b == '=')
                || (matches!(a, '<' | '>') && a == b)
                || (a == '-' && b == '>')
                || (matches!(a, '&' | '|') && a == b)
        }),
        _ => return Err("unknown lexer predicate".into()),
    })
}

pub fn graph(source: &str) -> R<String> {
    graph_with_predicates_impl(source, true, reference_predicate)
}

pub(super) fn graph_with_predicates(
    source: &str,
    predicate: impl FnMut(&str, char, Option<char>) -> R<bool>,
) -> R<String> {
    graph_with_predicates_impl(source, false, predicate)
}

fn graph_with_predicates_impl(
    source: &str,
    allow_text: bool,
    predicate: impl FnMut(&str, char, Option<char>) -> R<bool>,
) -> R<String> {
    let (tokens, _) = source_tokens(source, allow_text, false, predicate).map_err(|e| e.message)?;
    graph_from_tokens(tokens)
}

type TokenSpan = (usize, usize);
fn source_tokens(
    source: &str,
    allow_text: bool,
    capture_spans: bool,
    mut predicate: impl FnMut(&str, char, Option<char>) -> R<bool>,
) -> Result<(Vec<String>, Vec<TokenSpan>), SourceDiagnostic> {
    let diagnostic = |message: String, start, end| SourceDiagnostic::new(
        "lexical", message, SourceSpan::from_bytes(source, start, end)
    );
    if source.len() > 65536 {
        return Err(SourceDiagnostic::new("lexical", "source too large", None));
    }
    let mut tokens = Vec::new();
    let mut spans = Vec::new();
    let mut it = source.char_indices().peekable();
    while let Some((start, c)) = it.next() {
        let char_end = start + c.len_utf8();
        if predicate("whitespace", c, None).map_err(|e| diagnostic(e, start, char_end))? {
            continue;
        }
        let token_start = tokens.len();
        if allow_text && c == '"' {
            // Quoted UTF-8 remains lexical sugar for the same immutable Bytes.
            let mut value = String::new();
            loop {
                match it.next() {
                    Some((_, '"')) => break,
                    Some((at, x)) if !x.is_control() && x != '\\' => {
                        value.push(x);
                        if value.len() > 28 {
                            return Err(diagnostic("quoted literal exceeds 28 UTF-8 bytes".into(), start, at + x.len_utf8()));
                        }
                    }
                    Some((at, x)) => return Err(diagnostic("unterminated or unsupported quoted literal".into(), at, at + x.len_utf8())),
                    None => return Err(diagnostic("unterminated or unsupported quoted literal".into(), start, source.len())),
                }
            }
            let hex = value.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>();
            tokens.extend(["bytes".into(), "(".into(), format!("0x{hex}"), ")".into()]);
        } else if predicate("word", c, None).map_err(|e| diagnostic(e, start, char_end))? {
            let mut t = String::from(c);
            while let Some(&(at, x)) = it.peek() {
                if !predicate("word", x, None).map_err(|e| diagnostic(e, at, at + x.len_utf8()))? {
                    break;
                }
                t.push(it.next().unwrap().1);
            }
            tokens.push(t);
        } else if match it.peek() {
            Some(&(_, x)) => predicate("pair", c, Some(x)).map_err(|e| diagnostic(e, start, char_end))?,
            None => false,
        } {
            tokens.push(format!("{c}{}", it.next().unwrap().1));
        } else if predicate("single", c, None).map_err(|e| diagnostic(e, start, char_end))? {
            tokens.push(c.to_string());
        } else {
            return Err(diagnostic(format!("invalid character {c}"), start, char_end));
        }
        let end = it.peek().map(|&(at, _)| at).unwrap_or(source.len());
        if capture_spans {
            spans.extend((token_start..tokens.len()).map(|_| (start, end)));
        }
        if tokens.len() > 4096 {
            return Err(diagnostic("token budget exceeded".into(), start, end));
        }
    }
    Ok((tokens, spans))
}

pub(super) fn graph_diagnostic(source: &str) -> Result<(String, BTreeMap<String, (usize, usize)>), SourceDiagnostic> {
    let (tokens, spans) = source_tokens(source, true, true, reference_predicate)?;
    let to_bytes = |(start, end): TokenSpan| {
        if start > end || end > spans.len() { return None; }
        if start == end {
            let at = spans.get(start).map(|s|s.0).unwrap_or(source.len());
            return Some((at, at));
        }
        Some((spans[start].0, spans[end-1].1))
    };
    let mut trace = ParseTrace::default();
    let (graph, _) = graph_from_tokens_audited_impl(tokens, None, None, None, Some(&mut trace))
        .map_err(|message| SourceDiagnostic::new("syntax", message,
            trace.error.and_then(to_bytes).and_then(|(a,b)|SourceSpan::from_bytes(source,a,b))))?;
    // Keep byte ranges until a diagnostic is emitted. Do not rescan the entire
    // source to compute line/columns for every successful expression.
    let locations = trace.nodes.into_iter().filter_map(|(id, range)| to_bytes(range).map(|span|(id,span))).collect();
    Ok((graph, locations))
}

pub(super) fn graph_from_tokens(tokens: Vec<String>) -> R<String> {
    graph_from_tokens_with_operators(tokens, None)
}
pub(super) fn graph_from_tokens_with_operators(
    tokens: Vec<String>,
    operators: Option<&super::Program>,
) -> R<String> {
    graph_from_tokens_with_productions(tokens, operators, None)
}
pub(super) fn graph_from_tokens_with_productions(
    tokens: Vec<String>,
    operators: Option<&super::Program>,
    arithmetic: Option<(&super::Program, bool)>,
) -> R<String> {
    graph_from_tokens_audited(tokens, operators, arithmetic, None).map(|(graph, _)| graph)
}

pub(super) fn graph_from_tokens_audited(
    tokens: Vec<String>,
    operators: Option<&super::Program>,
    arithmetic: Option<(&super::Program, bool)>,
    audit: Option<bool>,
) -> R<(String, super::BootstrapFrontendReport)> {
    graph_from_tokens_audited_impl(tokens, operators, arithmetic, audit, None)
}
fn graph_from_tokens_audited_impl<'a>(
    tokens: Vec<String>,
    operators: Option<&'a super::Program>,
    arithmetic: Option<(&'a super::Program, bool)>,
    audit: Option<bool>,
    trace: Option<&'a mut ParseTrace>,
) -> R<(String, super::BootstrapFrontendReport)> {
    if tokens.len() > 4096 {
        return Err("token budget exceeded".into());
    }
    let mut p = Parser {
        trace,
        operators,
        arithmetic,
        tokens,
        pos: 0,
        nodes: vec![],
        facts: vec![],
        values: BTreeSet::new(),
        depth: 0,
        bindings: vec![],
        iteration_kinds: BTreeMap::new(),
        functions: BTreeSet::new(),
        calls: BTreeSet::new(),
        call_sites: vec![],
        audit,
        report: super::BootstrapFrontendReport::default(),
        decline_reason: String::new(),
    };
    while !p.peek().is_empty() {
        let start=p.pos;
        if let Err(message)=p.function() {
            p.mark_error(start,p.pos);
            return Err(message);
        }
    }
    if p.resolve_global("main")?.is_none() {
        return Err("missing main".into());
    }
    let mut targets = std::collections::BTreeMap::new();
    for name in p.calls.clone() {
        let declared = p.resolve_global(&name)?;
        // The ordinary hosted frontend may supply this prelude. Do not
        // pretend that the strict Bina-owned bootstrap path implements it.
        let target = declared.or_else(|| {
            if p.audit == Some(true) { None } else { p.standard_collection_import(&name) }
        });
        let Some(target) = target else {
            if let Some(trace) = p.trace.as_deref_mut() {
                trace.error = p.call_sites.iter().filter(|(_,_,called)| called == &name)
                    .find_map(|(_,node,_)| trace.nodes.get(node).copied());
            }
            return Err(format!("unknown function {name}"));
        };
        if target == "main" { return Err("main is not callable".into()); }
        targets.insert(name, Parser::target(&target));
    }
    for (fact, node, name) in &p.call_sites {
        p.facts[*fact] = format!("{node} target_role {}", targets[name]);
    }
    let mut out = String::from("wml 0\n");
    for (id, label) in [
        ("main", "main"),
        ("function_op", "function"),
        ("call_op", "call"),
        ("params_role", "parameters"),
        ("args_role", "arguments"),
        ("target_role", "target"),
        ("item_role", "item"),
        ("next_role", "next"),
        ("nil_list", "empty-list"),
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
        ("ne", "ne"),
        ("lt", "lt"),
        ("le", "le"),
        ("gt", "gt"),
        ("ge", "ge"),
        ("and", "and"),
        ("or", "or"),
        ("returns", "returns"),
        ("type_int", "IntType"),
        ("type_bool", "BoolType"),
    ] {
        out.push_str(&format!("node {id} label \"{label}\"\n"));
    }
    // Preserve the canonical graph of existing scalar-only programs.
    for (id, label) in [
        ("whileop", "while"),
        ("type_bytes", "BytesType"),
        ("type_ref", "RefType"),
        ("bytes_lit", "bytes"),
        ("byte_len_op", "byte_length"),
        ("assert_op", "assert"),
        ("byte_at_op", "byte_at"),
        ("byte_concat_op", "byte_concat"),
        ("byte_push_op", "byte_push"),
        ("div", "div"),
        ("rem", "rem"),
        ("bit_and", "bit_and"),
        ("bit_or", "bit_or"),
        ("bit_xor", "bit_xor"),
        ("shl", "shl"),
        ("shr", "shr"),

    ] {
        if p.facts.iter().any(|f| f.ends_with(&format!(" {id}"))) {
            out.push_str(&format!("node {id} label \"{label}\"\n"));
        }
    }
    let fold=p.facts.iter().any(|f| f.ends_with(" array_fold_op"));
    let foreach=p.facts.iter().any(|f| f.ends_with(" array_foreach_op"));
    if fold { out.push_str("node array_fold_op label \"array-fold\"\n"); }
    if fold || foreach {
        out.push_str("node fold_len label \"fold-len\"\nnode fold_get label \"fold-get\"\nnode fold_source label \"fold-source\"\n");
    }
    if foreach { out.push_str("node array_foreach_op label \"array-foreach\"\nnode fold_discard label \"fold-discard\"\n"); }
    if p.facts.iter().any(|f| f.ends_with(" byte_slice_op")) {
        out.push_str("node byte_slice_op label \"byte_slice\"\nnode slice_start label \"start\"\nnode slice_end label \"end\"\n");
    }
    for n in p.nodes {
        out.push_str(&n);
        out.push('\n')
    }
    for (i, f) in p.facts.iter().enumerate() {
        out.push_str(&format!("fact r{i}: {f}\n"))
    }
    Ok((out, p.report))
}
