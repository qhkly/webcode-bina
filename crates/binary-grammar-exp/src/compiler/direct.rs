//! Bounded host scheduler for the self-hosted Bina checked-package compiler.
//! The policy decides all lexical, syntactic, name, type and emission rules.
//! Continuations remain in this call and are never accepted from callers.
use super::{Bytes, HostImports, Program, Val, R};

pub const MAX_SOURCE_BYTES: usize = 65_534;
const MAX_STEPS: usize = 100_000;
const MAX_FUNCTION_STEPS: usize = 2_000;

struct Driver<'a> {
    policy: &'a Program,
    remaining: usize,
    host: Option<&'a mut dyn HostImports>,
}
impl Driver<'_> {
    fn call(&mut self, name: &str, args: &[Val]) -> R<Bytes> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or("direct compiler step budget exceeded")?;
        let result = match self.host.as_deref_mut() {
            Some(host) => self.policy.call_export_with_host(name, args, host),
            None => self.policy.call_export(name, args),
        };
        match result.map_err(|e| format!("{name}: {e}"))? {
            Val::Bytes(value) => Ok(value),
            _ => Err(format!("{name}: expected Bytes")),
        }
    }

    // The host reads only framing and progress, not grammar or AST semantics.
    fn resume(
        &mut self,
        name: &str,
        args: &[Val],
        min: usize,
        end: usize,
        unit: usize,
    ) -> R<Bytes> {
        let mut state = Bytes::new(&[])?;
        loop {
            let mut input = args.to_vec();
            input.push(Val::Bytes(state.clone()));
            let next = self.call(name, &input)?;
            let data = next.as_slice();
            if data.len() < min || next == state {
                return Err(format!("{name}: rejected or stalled"));
            }
            let cursor = word(data, 0)? * unit;
            let before = if state.as_slice().is_empty() {
                0
            } else {
                word(state.as_slice(), 0)? * unit
            };
            if cursor < before || cursor > end {
                return Err(format!("{name}: invalid continuation cursor"));
            }
            if cursor == end {
                return Ok(next);
            }
            state = next;
        }
    }

    fn functions(&mut self, src: &Val, table: &Val, index: &Bytes, globals: &Val) -> R<Bytes> {
        let records = index
            .as_slice()
            .get(13..)
            .ok_or("invalid declaration index")?;
        if records.len() % 11 != 0 {
            return Err("invalid declaration framing".into());
        }
        let mut assembly = Bytes::new(&[])?;
        for (i, d) in records.chunks_exact(11).enumerate() {
            let desc = Val::Bytes(Bytes::new(d)?);
            let ir = if d[8] == 2 {
                Bytes::new(&[])?
            } else {
                let mut state = Bytes::new(&[])?;
                let mut done = None;
                for _ in 0..MAX_FUNCTION_STEPS {
                    let next = self.call(
                        "function_resume",
                        &[
                            src.clone(),
                            table.clone(),
                            desc.clone(),
                            globals.clone(),
                            Val::Bytes(state.clone()),
                        ],
                    )?;
                    let data = next.as_slice();
                    if data.is_empty() || next == state || data[0] > 3 {
                        return Err(format!("function {}: rejected or stalled", i + 1));
                    }
                    if data[0] == 3 {
                        if data.len() <= 1 {
                            return Err("empty function result".into());
                        }
                        done = Some(Bytes::new(&data[1..])?);
                        break;
                    }
                    state = next;
                }
                done.ok_or("function continuation budget exceeded")?
            };
            assembly = self.call(
                "assemble_step",
                &[
                    src.clone(),
                    table.clone(),
                    Val::Bytes(index.clone()),
                    Val::Bytes(ir),
                    Val::Bytes(assembly),
                ],
            )?;
            if assembly.as_slice().is_empty() || word(assembly.as_slice(), 0)? != 13 + (i + 1) * 11
            {
                return Err("invalid assembly progress".into());
            }
        }
        self.call(
            "assemble_result",
            &[Val::Bytes(index.clone()), Val::Bytes(assembly)],
        )
    }
}
fn word(data: &[u8], offset: usize) -> R<usize> {
    let b = data
        .get(offset..offset + 2)
        .ok_or("invalid continuation framing")?;
    Ok(u16::from_be_bytes([b[0], b[1]]) as usize)
}

/// Run the supplied, trusted Bina compiler. No reference compiler fallback.
/// The checked reader independently validates the returned package.
pub fn compile_source_direct(policy: &Program, source: &str) -> R<Vec<u8>> {
    policy.require_linked()?;
    compile_source(policy, source, None)
}
/// Same Bina compiler pipeline with explicitly granted leaf modules. No
/// fallback to the ordinary interpreter if a native/host call fails.
pub fn compile_source_direct_with_host(
    policy: &Program,
    source: &str,
    host: &mut dyn HostImports,
) -> R<Vec<u8>> {
    for import in policy.imports() {
        if !host.supports(&import) {
            return Err(format!(
                "ungranted compiler import {}.{}",
                import.alias, import.name
            ));
        }
    }
    compile_source(policy, source, Some(host))
}
fn compile_source<'a>(
    policy: &'a Program,
    source: &str,
    host: Option<&'a mut dyn HostImports>,
) -> R<Vec<u8>> {
    if source.is_empty() || source.len() > MAX_SOURCE_BYTES {
        return Err("direct compiler source size out of bounds".into());
    }
    let mut driver = Driver {
        policy,
        remaining: MAX_STEPS,
        host,
    };
    let input = Val::Bytes(Bytes::new(source.as_bytes())?);
    let scan = driver.resume("scan_resume", &[input.clone()], 4, source.len(), 1)?;
    let raw = Bytes::new(&scan.as_slice()[4..])?;
    if raw.as_slice().is_empty() || raw.as_slice().len() > 4096 * 9 || raw.as_slice().len() % 9 != 0
    {
        return Err("invalid token table framing".into());
    }
    let qualified = driver.resume(
        "qualify_resume",
        &[Val::Bytes(raw.clone())],
        2,
        raw.as_slice().len(),
        1,
    )?;
    let table = Bytes::new(&qualified.as_slice()[2..])?;
    if table.as_slice().is_empty()
        || table.as_slice().len() % 9 != 0
        || table.as_slice().len() > raw.as_slice().len()
    {
        return Err("invalid qualified table framing".into());
    }
    let len = table.as_slice().len();
    let table = Val::Bytes(table);
    let index = driver.resume("index_resume", &[table.clone()], 13, len, 9)?;
    let globals = driver.resume(
        "globals_resume",
        &[input.clone(), table.clone(), Val::Bytes(index.clone())],
        4,
        index.as_slice().len(),
        1,
    )?;
    let package = driver.functions(
        &input,
        &table,
        &index,
        &Val::Bytes(Bytes::new(&globals.as_slice()[4..])?),
    )?;
    super::load_compiled_package(package.as_slice())?;
    Ok(package.as_slice().to_vec())
}
