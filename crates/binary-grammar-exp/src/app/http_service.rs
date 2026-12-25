//! Strict, sequential, loopback-only HTTP/1.1 pilot. Not a production Internet service.
use super::{R, read_service::ReadService};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    path::Path,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
const MAX_HEADER: usize = 4096;
const MAX_BODY: usize = 4096;
const DEADLINE: Duration = Duration::from_secs(2);
const TOKEN_LIFETIME: Duration = Duration::from_secs(900);
struct Rejection(u16, &'static str);
type HttpResult<T> = Result<T, Rejection>;
enum Request {
    Status,
    Describe,
    Query {
        operation: String,
        args: Vec<String>,
    },
    Call {
        service: String,
        operation: String,
        version: String,
        args: Vec<String>,
    },
}
fn invalid() -> Rejection {
    Rejection(400, "invalid_request")
}
fn read_more(s: &mut TcpStream, start: Instant, buf: &mut Vec<u8>, max: usize) -> HttpResult<()> {
    let left = DEADLINE
        .checked_sub(start.elapsed())
        .filter(|d| !d.is_zero())
        .ok_or(Rejection(408, "request_timeout"))?;
    s.set_read_timeout(Some(left))
        .map_err(|_| Rejection(408, "request_timeout"))?;
    if buf.len() >= max {
        return Err(Rejection(413, "request_budget"));
    }
    let mut bytes = [0u8; 512];
    let limit = bytes.len().min(max - buf.len());
    let n = s
        .read(&mut bytes[..limit])
        .map_err(|_| Rejection(408, "request_timeout_or_closed"))?;
    if n == 0 {
        return Err(invalid());
    }
    buf.extend_from_slice(&bytes[..n]);
    Ok(())
}
fn parse(s: &mut TcpStream, host: &str, token: &[u8], started: Instant, text_read: bool) -> HttpResult<Request> {
    let start = Instant::now();
    let mut raw = Vec::new();
    let end = loop {
        if let Some(i) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        read_more(s, start, &mut raw, MAX_HEADER)?;
    };
    let (route, length) = {
        let mut headers = [httparse::EMPTY_HEADER; 32];
        let mut r = httparse::Request::new(&mut headers);
        if !matches!(r.parse(&raw[..end]),Ok(httparse::Status::Complete(n))if n==end)
            || r.version != Some(1)
        {
            return Err(invalid());
        }
        let route = match (r.method, r.path) {
            (Some("GET"), Some("/v1/status")) => 0,
            (Some("POST"), Some("/v1/query")) => 1,
            (Some("GET"), Some("/v1/interface")) => 2,
            (Some("POST"), Some("/v1/call")) => 3,
            _ => return Err(Rejection(404, "not_found")),
        };
        let status = route % 2 == 0;
        let mut auth = None;
        let mut hostname = None;
        let mut length = None;
        let mut content_type = None;
        for h in r.headers.iter() {
            let slot = if h.name.eq_ignore_ascii_case("authorization") {
                &mut auth
            } else if h.name.eq_ignore_ascii_case("host") {
                &mut hostname
            } else if h.name.eq_ignore_ascii_case("content-length") {
                &mut length
            } else if h.name.eq_ignore_ascii_case("content-type") {
                &mut content_type
            } else if ["transfer-encoding", "expect", "upgrade", "origin"]
                .iter()
                .any(|n| h.name.eq_ignore_ascii_case(n))
            {
                return Err(invalid());
            } else {
                continue;
            };
            if slot.replace(h.value).is_some() {
                return Err(invalid());
            }
        }
        if hostname != Some(host.as_bytes()) {
            return Err(invalid());
        }
        let given = auth.and_then(|a| a.strip_prefix(b"Bearer "));
        if started.elapsed() >= TOKEN_LIFETIME
            || !given.is_some_and(|v| v.len() == token.len() && bool::from(v.ct_eq(token)))
        {
            return Err(Rejection(401, "unauthenticated"));
        }
        let length = match length {
            None if status => 0,
            Some(v) if !v.is_empty() && v.iter().all(u8::is_ascii_digit) => std::str::from_utf8(v)
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .ok_or(invalid())?,
            _ => return Err(invalid()),
        };
        if length > MAX_BODY {
            return Err(Rejection(413, "request_budget"));
        }
        if status && length != 0 {
            return Err(invalid());
        }
        if !status && content_type != Some(b"application/x-www-form-urlencoded".as_slice()) {
            return Err(Rejection(415, "unsupported_media_type"));
        }
        (route, length)
    };
    let expected = end + length;
    if raw.len() > expected {
        return Err(invalid());
    }
    while raw.len() < expected {
        read_more(s, start, &mut raw, expected)?;
    }
    if route == 0 {
        return Ok(Request::Status);
    }
    if route == 2 {
        return Ok(Request::Describe);
    }
    let mut op = None;
    let mut service = None;
    let mut version = None;
    let mut args = Vec::new();
    for (key, value) in form_urlencoded::parse(&raw[end..]) {
        // Only explicitly marked read interfaces accept the exact local text
        // wire format, and only in version-bound argument positions. Existing
        // ordinary/Key128 parsing keeps the original name whitelist.
        let value = if text_read && route == 3 && key == "arg" && value.starts_with("text:") {
            crate::value_domain::ValueEncoding::Text15.parse_input(&value).map_err(|_|invalid())?;
            value.into_owned()
        } else { super::name(&value).map_err(|_| invalid())? };
        match key.as_ref() {
            "operation" if op.is_none() => op = Some(value),
            "arg" if args.len() < 64 => args.push(value),
            "service" if route == 3 && service.is_none() => service = Some(value),
            "version"
                if route == 3
                    && version.is_none()
                    && value.len() == 64
                    && value.bytes().all(|c| c.is_ascii_hexdigit()) =>
            {
                version = Some(value)
            }
            _ => return Err(invalid()),
        }
    }
    let operation = op.filter(|v| v != "status").ok_or(invalid())?;
    if route == 1 {
        Ok(Request::Query { operation, args })
    } else {
        Ok(Request::Call {
            service: service.ok_or(invalid())?,
            operation,
            version: version.ok_or(invalid())?,
            args,
        })
    }
}
fn send(s: &mut TcpStream, status: u16, body: &str) {
    let phrase = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        _ => "Internal Server Error",
    };
    let challenge = if status == 401 {
        "WWW-Authenticate: Bearer\r\n"
    } else {
        ""
    };
    let _ = s.set_write_timeout(Some(DEADLINE));
    let _ = write!(
        s,
        "HTTP/1.1 {status} {phrase}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n{challenge}\r\n{body}",
        body.len()
    );
}
fn reject(s: &mut TcpStream, Rejection(status, code): Rejection) {
    send(s, status, &format!("{{\"error\":\"{code}\"}}"));
}
fn audit(principal: &str, op: &str, outcome: &str) {
    eprintln!("BINA_HTTP_ACCESS principal={principal} operation={op} outcome={outcome}");
}
/// Bearer is an ephemeral 32-byte random hex token supplied in the process
/// environment, never a URL, argv, or audit field. No TLS; hard loopback binding.
pub fn serve(declaration: &Path, store: &Path, port: u16, operations: &[String]) -> R<()> {
    serve_inner(declaration, store, port, operations, None)
}
/// Experimental, explicit, one-command loopback mode. Uses a different token
/// environment name so ordinary query credentials cannot silently authorize it.
pub fn serve_command_pilot(
    declaration: &Path,
    store: &Path,
    port: u16,
    command: &str,
    reads: &[String],
) -> R<()> {
    serve_inner(declaration, store, port, reads, Some(command))
}
fn serve_inner(
    declaration: &Path,
    store: &Path,
    port: u16,
    operations: &[String],
    pilot: Option<&str>,
) -> R<()> {
    let variable = if pilot.is_some() {
        "BINA_COMMAND_PILOT_TOKEN"
    } else {
        "BINA_QUERY_TOKEN"
    };
    let token = std::env::var(variable).map_err(|_| format!("{variable} required"))?;
    if token.len() != 64 || !token.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Err(format!("{variable} must be 64 hex characters"));
    }
    let mut service = match pilot {
        Some(command) => ReadService::open_pilot(declaration, store, command, operations)?,
        None => ReadService::open_http(declaration, store, operations)?,
    };
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
        .map_err(|e| format!("loopback listen: {e}"))?;
    let host = listener
        .local_addr()
        .map_err(|_| "listener address")?
        .to_string();
    let started = Instant::now();
    eprintln!(
        "BINA_HTTP_READY address={host} read_operations={} command_pilot={}",
        service.len(),
        pilot.is_some()
    );
    for peer in listener.incoming() {
        let mut s = peer.map_err(|_| "accept failed")?;
        match parse(&mut s, &host, token.as_bytes(), started, service.allows_text_wire()) {
            Err(e) => {
                audit("unverified", "rejected", e.1);
                reject(&mut s, e);
            }
            Ok(q) => {
                let (op, result) = match q {
                    Request::Status => service.invoke("status", &[])?,
                    Request::Describe => {
                        if service.has_interface() {
                            ("interface", Ok(service.describe()?))
                        } else {
                            audit("configured-token", "denied", "not_found");
                            reject(&mut s, Rejection(404, "no_native_interface"));
                            continue;
                        }
                    }
                    Request::Query { operation, args } => {
                        if service.has_interface() {
                            audit("configured-token", "version", "required");
                            reject(&mut s, Rejection(409, "version_required"));
                            continue;
                        } else {
                            service.invoke(&operation, &args)?
                        }
                    }
                    Request::Call {
                        service: identity,
                        operation,
                        version,
                        args,
                    } => service.invoke_versioned(&identity, &operation, &version, &args)?,
                };
                match result {
                    Ok(body) if body.len() <= MAX_BODY => {
                        audit("configured-token", op, "ok");
                        send(&mut s, 200, &body);
                    }
                    Ok(_) => {
                        audit("configured-token", op, "response_budget");
                        reject(&mut s, Rejection(500, "response_budget"));
                    }
                    Err(_) => {
                        audit("configured-token", op, "rejected");
                        reject(
                            &mut s,
                            if op == "denied" {
                                Rejection(403, "operation_not_authorized")
                            } else if op == "version" {
                                Rejection(409, "version_mismatch")
                            } else if pilot == Some(op) {
                                Rejection(400, "command_rejected")
                            } else {
                                Rejection(400, "query_rejected")
                            },
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expired_token_cannot_authenticate() {
        // Simulated elapsed time; actual transport and parser, no 15-minute sleep.
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = l.local_addr().unwrap();
        let mut client = TcpStream::connect(address).unwrap();
        let (mut server, _) = l.accept().unwrap();
        let test_token = "a".repeat(64);
        write!(client,"GET /v1/status HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {test_token}\r\n\r\n").unwrap();
        assert!(matches!(
            parse(
                &mut server,
                &address.to_string(),
                test_token.as_bytes(),
                Instant::now() - TOKEN_LIFETIME,
                false,
            ),
            Err(Rejection(401, "unauthenticated"))
        ));
    }
}
