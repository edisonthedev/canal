//! The localhost HTTP bridge: a few JSON endpoints plus one built-in test page.
//!
//! Security model (this is a control channel for local hardware, so it is deliberately strict):
//!   * Binds 127.0.0.1 only, never an external interface.
//!   * The Host header must name this exact server (stops DNS-rebinding from a web page).
//!   * Any Origin must be this server itself; cross-site fetches (Sec-Fetch-Site) are refused.
//!     The one exception is the site named with --allow-origin, once it has been paired (see
//!     pairing.rs): it gets CORS answers, on the control routes only.
//!   * Every /api call needs a per-session random token; the built-in page's token is only handed
//!     to the page this server itself serves, the paired site has its own, and neither is ever
//!     logged or stored.
//!   * POSTs must be application/json (forces a CORS preflight for foreign pages, which is only
//!     answered for the allowed site), bodies are capped at 4 KB, headers at 8 KB, and sockets
//!     time out after 3 s.
//!   * At most 8 connections are handled at once; the rest are dropped.
//! Idle cost: the process just blocks in accept(); threads exist only while a request is running.

use crate::controls::{App, Fail, Pace};
use crate::json::{self, Json};
use crate::pairing::{ct_eq, percent_decode, Pairing, Refusal};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::{thread, time::Duration, time::Instant};

const INDEX: &str = include_str!("index.html");
const PAIR_PAGE: &str = include_str!("pair.html");
/// What a paired page may call. Everything else (the page itself, granting a pairing) is for
/// Canal's own page only.
const APP_ROUTES: [&str; 8] = ["/api/controls", "/api/state", "/api/battery", "/api/set", "/api/eq_reset", "/api/apply", "/api/unpair", "/api/quit"];
const MAX_HEADER: usize = 8 * 1024;
const MAX_BODY: usize = 4 * 1024;
const MAX_CONNECTIONS: usize = 8;
/// A whole request (headers and body) must arrive within this long. The per-read timeout alone
/// is not enough: a client sending one byte every couple of seconds would never trip it.
const REQUEST_DEADLINE: Duration = Duration::from_secs(5);
const READ_TIMEOUT: Duration = Duration::from_secs(3);
/// Headers that must appear at most once. Two copies are how request-smuggling tricks start.
const SINGLE_HEADERS: [&str; 8] = ["host", "origin", "content-length", "content-type", "transfer-encoding", "x-bridge-token", "sec-fetch-site", "authorization"];

enum Job {
    Controls,
    State,
    Battery,
    Set(String, Json),
    ResetEq(String),
    Apply(Json),
    Shutdown,
}

/// What the worker answers: an HTTP status and a JSON body.
type Answer = (u16, String);

struct Msg {
    job: Job,
    reply: mpsc::Sender<Answer>,
}

struct Ctx {
    token: String,
    port: u16,
    tx: mpsc::Sender<Msg>,
    pairing: Mutex<Pairing>,
}

impl Ctx {
    /// The pairing state. A panic elsewhere must not lock everyone out, so a poisoned lock is
    /// used as it is.
    fn pairing(&self) -> MutexGuard<'_, Pairing> {
        self.pairing.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
    fn GetProcAddress(module: *mut std::ffi::c_void, name: *const std::ffi::c_char) -> *mut std::ffi::c_void;
}

/// 128 random bits from the OS generator (bcryptprimitives!ProcessPrng), hex encoded.
fn make_token() -> Result<String, String> {
    let name: Vec<u16> = "bcryptprimitives.dll\0".encode_utf16().collect();
    // SAFETY: loading a system DLL by name and looking up one documented export.
    unsafe {
        let lib = LoadLibraryW(name.as_ptr());
        if lib.is_null() {
            return Err("no OS random generator available".into());
        }
        let p = GetProcAddress(lib, c"ProcessPrng".as_ptr());
        if p.is_null() {
            return Err("no OS random generator available".into());
        }
        let prng: extern "system" fn(*mut u8, usize) -> i32 = std::mem::transmute(p);
        let mut bytes = [0u8; 16];
        if prng(bytes.as_mut_ptr(), bytes.len()) == 0 {
            return Err("OS random generator failed".into());
        }
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }
}

#[repr(C)]
struct SockAddrIn {
    family: u16,
    port: u16,
    addr: [u8; 4],
    zero: [u8; 8],
}

#[link(name = "ws2_32")]
extern "system" {
    fn WSAStartup(version: u16, data: *mut u8) -> i32;
    fn socket(family: i32, kind: i32, protocol: i32) -> usize;
    fn setsockopt(s: usize, level: i32, name: i32, value: *const u8, len: i32) -> i32;
    fn bind(s: usize, addr: *const SockAddrIn, len: i32) -> i32;
    fn listen(s: usize, backlog: i32) -> i32;
    fn closesocket(s: usize) -> i32;
}

/// Listens on 127.0.0.1 with SO_EXCLUSIVEADDRUSE. Without it, Windows lets another program bind
/// the same port with SO_REUSEADDR and quietly receive some of our connections, which would let
/// an impostor pose as the bridge. With it, only one listener can ever own the port.
fn exclusive_listener(port: u16) -> Result<TcpListener, String> {
    use std::os::windows::io::{FromRawSocket, RawSocket};
    const AF_INET: i32 = 2;
    const SOCK_STREAM: i32 = 1;
    const SOL_SOCKET: i32 = 0xFFFF;
    const SO_EXCLUSIVEADDRUSE: i32 = !4; // the complement of SO_REUSEADDR, as winsock defines it
    let cannot = |why: &str| format!("cannot listen on 127.0.0.1:{port}: {why}");
    let mut wsa_data = [0u8; 512];
    // SAFETY: plain winsock calls. The buffer is larger than WSADATA; the socket is either handed
    // to the TcpListener (which then owns and closes it) or closed here on every failure path.
    unsafe {
        if WSAStartup(0x0202, wsa_data.as_mut_ptr()) != 0 {
            return Err(cannot("network stack unavailable"));
        }
        let s = socket(AF_INET, SOCK_STREAM, 6);
        if s == usize::MAX {
            return Err(cannot("could not create a socket"));
        }
        let on: u32 = 1;
        let addr = SockAddrIn { family: AF_INET as u16, port: port.to_be(), addr: [127, 0, 0, 1], zero: [0; 8] };
        if setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, &on as *const u32 as *const u8, 4) != 0 {
            closesocket(s);
            return Err(cannot("could not lock the port"));
        }
        if bind(s, &addr, std::mem::size_of::<SockAddrIn>() as i32) != 0 || listen(s, 16) != 0 {
            closesocket(s);
            return Err(cannot("the port is in use (is Canal already running?)"));
        }
        Ok(TcpListener::from_raw_socket(s as RawSocket))
    }
}

/// `allowed_origin` is the one web page allowed to pair with this bridge (`--allow-origin`), or
/// none, in which case there is no pairing and no cross-origin access at all.
pub fn serve(port: u16, allowed_origin: Option<String>) -> Result<(), String> {
    let token = make_token()?;
    let listener = exclusive_listener(port)?;

    // One worker thread owns every device (HID + THX/COM) and runs jobs one at a time.
    let (tx, rx) = mpsc::channel::<Msg>();
    thread::Builder::new()
        .name("worker".into())
        .spawn(move || {
            let mut app = App::new();
            for msg in rx {
                let out: Answer = match msg.job {
                    Job::Controls => (200, app.controls_json()),
                    Job::State => (200, app.state_json()),
                    Job::Battery => (200, app.battery_json()),
                    Job::Set(id, v) => {
                        let done = app.set(&id, &v);
                        reply(done, app.pace())
                    }
                    Job::ResetEq(id) => {
                        let done = app.reset_eq(&id);
                        reply(done, app.pace())
                    }
                    Job::Apply(values) => {
                        let done = app.apply(&values);
                        reply(done, app.pace())
                    }
                    Job::Shutdown => {
                        app.shutdown();
                        (200, "{\"ok\":true}".to_string())
                    }
                };
                let _ = msg.reply.send(out);
            }
        })
        .map_err(|e| format!("cannot start worker: {e}"))?;

    let ctx = Arc::new(Ctx { token, port, tx, pairing: Mutex::new(Pairing::new(allowed_origin)) });
    let live = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // Usually a shortage of sockets or memory, which trying again at once only worsens.
            thread::sleep(Duration::from_millis(100));
            continue;
        };
        if live.load(Ordering::SeqCst) >= MAX_CONNECTIONS || !stream.peer_addr().map_or(false, |a| a.ip().is_loopback()) {
            continue; // dropped
        }
        live.fetch_add(1, Ordering::SeqCst);
        let (ctx, live2) = (ctx.clone(), live.clone());
        let spawned = thread::Builder::new().stack_size(128 * 1024).spawn(move || {
            handle(stream, &ctx);
            live2.fetch_sub(1, Ordering::SeqCst);
        });
        if spawned.is_err() {
            live.fetch_sub(1, Ordering::SeqCst);
        }
    }
    Ok(())
}

fn error_body(e: &str) -> String {
    format!("{{\"ok\":false,\"error\":{}}}", json::quote(e))
}

/// A throttled request gets HTTP 429 and says how long to wait; every other outcome keeps the
/// plain `ok` / `error` body with status 200 that clients already understand. While the ladder is
/// pressing, the answer also says how hard, so a page can show it.
fn reply(r: Result<String, Fail>, pace: Pace) -> Answer {
    let pace = if pace.level == 0 { String::new() } else { format!(",\"pace\":{{\"level\":{},\"hold_ms\":{}}}", pace.level, pace.hold.as_millis()) };
    match r {
        Ok(v) => (200, format!("{{\"ok\":true,\"value\":{v}{pace}}}")),
        Err(Fail { message, retry_after_ms: Some(ms) }) => (429, format!("{{\"ok\":false,\"error\":{},\"retry_after_ms\":{ms}{pace}}}", json::quote(&message))),
        Err(f) => (200, format!("{{\"ok\":false,\"error\":{}{pace}}}", json::quote(&f.message))),
    }
}

struct Request {
    method: String,
    path: String,
    /// Everything after `?`, still percent-encoded. Only `/pair` reads it.
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Gives the next read whatever is left of the request's time budget (at most READ_TIMEOUT).
fn arm(s: &TcpStream, started: Instant) -> Result<(), u16> {
    let left = REQUEST_DEADLINE.checked_sub(started.elapsed()).filter(|d| !d.is_zero()).ok_or(408u16)?;
    s.set_read_timeout(Some(left.min(READ_TIMEOUT))).map_err(|_| 408u16)
}

fn read_request(s: &mut TcpStream) -> Result<Request, u16> {
    let started = Instant::now();
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    let end = loop {
        if let Some(p) = find(&buf, b"\r\n\r\n") {
            // The end can arrive in the same read that goes over the limit.
            if p + 4 > MAX_HEADER {
                return Err(413);
            }
            break p + 4;
        }
        if buf.len() > MAX_HEADER {
            return Err(413);
        }
        arm(s, started)?;
        let n = s.read(&mut chunk).map_err(|_| 408u16)?;
        if n == 0 {
            return Err(400);
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = std::str::from_utf8(&buf[..end - 4]).map_err(|_| 400u16)?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().ok_or(400u16)?.split(' ');
    let method = first.next().ok_or(400u16)?.to_string();
    let target = first.next().ok_or(400u16)?;
    if !first.next().map_or(false, |v| v.starts_with("HTTP/1.")) || !target.starts_with('/') {
        return Err(400);
    }
    let target = target.split('#').next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (path, query) = (path.to_string(), query.to_string());
    let mut headers = Vec::new();
    for line in lines {
        let (k, v) = line.split_once(':').ok_or(400u16)?;
        headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
    }
    let mut req = Request { method, path, query, headers, body: Vec::new() };
    if SINGLE_HEADERS.iter().any(|name| req.headers.iter().filter(|(k, _)| k == name).count() > 1) {
        return Err(400);
    }
    if req.header("transfer-encoding").is_some() {
        return Err(400);
    }
    let len: usize = match req.header("content-length") {
        // Digits only: no sign, no spaces, no lists. A number too big to parse is "too large".
        Some(v) if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => v.parse().map_err(|_| 413u16)?,
        Some(_) => return Err(400),
        None => 0,
    };
    if len > MAX_BODY {
        return Err(413);
    }
    let mut body = buf[end..].to_vec();
    while body.len() < len {
        arm(s, started)?;
        let n = s.read(&mut chunk).map_err(|_| 408u16)?;
        if n == 0 {
            return Err(400);
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(len);
    req.body = body;
    Ok(req)
}

/// Response headers that let the one paired page read an answer. Empty for everyone else, which
/// is what keeps every other origin locked out: without them, a browser refuses to hand the
/// response to the page.
fn cors_headers(origin: &str) -> String {
    format!("Access-Control-Allow-Origin: {origin}\r\nVary: Origin\r\n")
}

fn send(s: &mut TcpStream, status: u16, ctype: &str, body: &[u8], cors: &str) {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        421 => "Misdirected Request",
        429 => "Too Many Requests",
        _ => "Error",
    };
    // Answers that name an origin (the paired page) must also be allowed to be read by it.
    let corp = if cors.is_empty() { "same-origin" } else { "cross-origin" };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\n\
         Cross-Origin-Resource-Policy: {corp}\r\n{cors}\
         Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
    let _ = s.flush();
    let _ = s.shutdown(Shutdown::Both);
}

/// True only for the JSON media type itself (parameters such as charset are fine). A prefix
/// match would also accept things like "application/jsonp".
fn is_json(content_type: &str) -> bool {
    content_type.split(';').next().map_or(false, |m| m.trim().eq_ignore_ascii_case("application/json"))
}

fn ask(ctx: &Ctx, job: Job) -> Answer {
    let (rtx, rrx) = mpsc::channel();
    if ctx.tx.send(Msg { job, reply: rtx }).is_err() {
        return (200, error_body("bridge worker stopped"));
    }
    // A profile moves many settings, one after another, so it is given longer than a single one.
    rrx.recv_timeout(Duration::from_secs(45)).unwrap_or_else(|_| (200, error_body("timed out talking to the headset")))
}

fn handle(mut s: TcpStream, ctx: &Ctx) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
    let _ = s.set_nodelay(true);
    let req = match read_request(&mut s) {
        Ok(r) => r,
        Err(code) => return send(&mut s, code, "text/plain", b"bad request", ""),
    };

    // Host / Origin / fetch-site checks come first, for every route.
    let port = ctx.port;
    let host_ok = req.header("host").map_or(false, |h| h.eq_ignore_ascii_case(&format!("127.0.0.1:{port}")) || h.eq_ignore_ascii_case(&format!("localhost:{port}")));
    if !host_ok {
        return send(&mut s, 421, "text/plain", b"wrong host", "");
    }
    let is_own = |o: &str| o.eq_ignore_ascii_case(&format!("http://127.0.0.1:{port}")) || o.eq_ignore_ascii_case(&format!("http://localhost:{port}"));
    let app_origin: Option<String> = ctx.pairing().origin().map(String::from);

    // The pairing window is opened by a navigation: it carries no Origin and is cross-site by
    // nature, so it is judged by its own rules before the general ones below.
    if req.method == "GET" && req.path == "/pair" {
        return pair_page(&mut s, ctx, &req, app_origin.as_deref());
    }

    // Who is asking: Canal's own page (or a local tool), or the one paired web page. Any other
    // origin is refused outright.
    let from_app = match req.header("origin") {
        None => false,
        Some(o) if is_own(o) => false,
        Some(o) if app_origin.as_deref() == Some(o) => true,
        Some(_) => return send(&mut s, 403, "text/plain", b"foreign origin", ""),
    };
    let cors = if from_app { cors_headers(app_origin.as_deref().unwrap_or("")) } else { String::new() };
    let site = req.header("sec-fetch-site");
    if from_app {
        if !matches!(site, Some("cross-site") | Some("same-site")) {
            return send(&mut s, 403, "text/plain", b"cross-site request expected", &cors);
        }
    } else if let Some(site) = site {
        if site != "same-origin" && site != "none" {
            return send(&mut s, 403, "text/plain", b"cross-site request", "");
        }
    }
    let reply = |s: &mut TcpStream, code: u16, ctype: &str, body: &[u8]| send(s, code, ctype, body, &cors);
    let json_type = "application/json; charset=utf-8";

    if from_app && req.method == "OPTIONS" {
        return preflight(&mut s, &req, &cors);
    }
    if from_app && !APP_ROUTES.contains(&req.path.as_str()) {
        return reply(&mut s, 403, json_type, b"{\"ok\":false,\"error\":\"not available to this page\"}");
    }
    if req.method == "POST" && req.path == "/pair/grant" {
        return grant(&mut s, ctx, &req, &is_own);
    }

    let is_api = req.path.starts_with("/api/");
    if is_api {
        let presented = req.header("x-bridge-token").unwrap_or("");
        let ok = if from_app { ctx.pairing().accepts(presented) } else { ct_eq(presented.as_bytes(), ctx.token.as_bytes()) };
        if !ok {
            return reply(&mut s, 401, json_type, b"{\"ok\":false,\"error\":\"missing or wrong token\"}");
        }
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => {
            let page = INDEX.replace("__TOKEN__", &ctx.token);
            reply(&mut s, 200, "text/html; charset=utf-8", page.as_bytes())
        }
        ("GET", "/favicon.ico") => reply(&mut s, 204, "text/plain", b""),
        ("GET", "/api/controls") | ("GET", "/api/state") | ("GET", "/api/battery") => {
            let job = match req.path.as_str() {
                "/api/controls" => Job::Controls,
                "/api/state" => Job::State,
                _ => Job::Battery,
            };
            let (code, body) = ask(ctx, job);
            reply(&mut s, code, json_type, body.as_bytes())
        }
        ("POST", "/api/set") | ("POST", "/api/eq_reset") | ("POST", "/api/apply") | ("POST", "/api/quit") | ("POST", "/api/unpair") => {
            if !req.header("content-type").map_or(false, is_json) {
                return reply(&mut s, 400, json_type, b"{\"ok\":false,\"error\":\"content-type must be application/json\"}");
            }
            if req.path == "/api/unpair" {
                ctx.pairing().revoke();
                return reply(&mut s, 200, json_type, b"{\"ok\":true}");
            }
            if req.path == "/api/quit" {
                // Let go of the audio device first, then confirm, then end the process.
                let (_, answer) = ask(ctx, Job::Shutdown);
                reply(&mut s, 200, json_type, answer.as_bytes());
                std::process::exit(0);
            }
            let parsed = std::str::from_utf8(&req.body).map_err(|_| "body is not UTF-8".to_string()).and_then(Json::parse);
            let body = match parsed {
                Ok(b) => b,
                Err(e) => return reply(&mut s, 400, json_type, error_body(&e).as_bytes()),
            };
            if req.path == "/api/apply" {
                let (code, out) = match body.get("values") {
                    Some(v) => ask(ctx, Job::Apply(v.clone())),
                    None => (200, error_body("missing \"values\"")),
                };
                return reply(&mut s, code, json_type, out.as_bytes());
            }
            let Some(id) = body.get("id").and_then(Json::as_str) else {
                return reply(&mut s, 400, json_type, error_body("missing \"id\"").as_bytes());
            };
            let (code, out) = if req.path == "/api/eq_reset" {
                ask(ctx, Job::ResetEq(id.to_string()))
            } else {
                match body.get("value") {
                    Some(v) => ask(ctx, Job::Set(id.to_string(), v.clone())),
                    None => (200, error_body("missing \"value\"")),
                }
            };
            reply(&mut s, code, json_type, out.as_bytes())
        }
        (_, "/") | (_, "/api/controls") | (_, "/api/state") | (_, "/api/battery") | (_, "/api/set") | (_, "/api/eq_reset") | (_, "/api/apply") | (_, "/api/quit") | (_, "/api/unpair") | (_, "/pair") | (_, "/pair/grant") => {
            reply(&mut s, 405, "text/plain", b"method not allowed")
        }
        _ => reply(&mut s, 404, "text/plain", b"not found"),
    }
}

/// Answers the browser's permission check before a cross-origin request: yes, for the paired
/// page's origin, for the two methods and two headers the app uses, on the app's routes only.
/// Nothing is granted to anyone else (they never get here: other origins are refused earlier).
fn preflight(s: &mut TcpStream, req: &Request, cors: &str) {
    let route = req.path.as_str();
    let reads = matches!(route, "/api/controls" | "/api/state" | "/api/battery");
    let writes = matches!(route, "/api/set" | "/api/eq_reset" | "/api/apply" | "/api/unpair" | "/api/quit");
    let method_ok = match req.header("access-control-request-method") {
        Some("GET") => reads,
        Some("POST") => writes,
        _ => false,
    };
    let headers_ok = req
        .header("access-control-request-headers")
        .map_or(true, |h| h.trim().is_empty() || h.split(',').all(|x| matches!(x.trim().to_ascii_lowercase().as_str(), "x-bridge-token" | "content-type")));
    if !(method_ok && headers_ok) {
        return send(s, 403, "text/plain", b"not allowed", "");
    }
    let mut extra = format!("{cors}Access-Control-Allow-Methods: GET, POST\r\nAccess-Control-Allow-Headers: X-Bridge-Token, Content-Type\r\nAccess-Control-Max-Age: 600\r\n");
    // Chrome versions that still ask the older "private network" way expect this answer too.
    if req.header("access-control-request-private-network") == Some("true") {
        extra.push_str("Access-Control-Allow-Private-Network: true\r\n");
    }
    send(s, 204, "text/plain", b"", &extra)
}

/// The pairing window. Served only when pairing is switched on, only to a real navigation, and
/// only when the request names the allowed origin exactly.
fn pair_page(s: &mut TcpStream, ctx: &Ctx, req: &Request, allowed: Option<&str>) {
    let Some(allowed) = allowed else { return send(s, 404, "text/plain", b"not found", "") };
    let navigation = req.header("sec-fetch-mode") == Some("navigate") && req.header("sec-fetch-dest") == Some("document");
    if req.header("origin").is_some() || !navigation {
        return send(s, 403, "text/plain", b"open this from the app", "");
    }
    let asked = req.query.strip_prefix("origin=").and_then(percent_decode);
    if asked.as_deref() != Some(allowed) {
        return send(s, 403, "text/plain", b"this site is not allowed", "");
    }
    let Ok(ticket) = make_token() else { return send(s, 500, "text/plain", b"no random numbers available", "") };
    ctx.pairing().offer(ticket.clone(), Instant::now());
    let page = PAIR_PAGE.replace("__ORIGIN__", allowed).replace("__TICKET__", &ticket);
    send(s, 200, "text/html; charset=utf-8", page.as_bytes(), "")
}

/// Trades the pairing window's ticket for the app token. Only the window itself (same origin as
/// Canal) can ask; the ticket, not the API token, is the credential.
fn grant(s: &mut TcpStream, ctx: &Ctx, req: &Request, is_own: &dyn Fn(&str) -> bool) {
    let json_type = "application/json; charset=utf-8";
    if ctx.pairing().origin().is_none() {
        return send(s, 404, "text/plain", b"not found", "");
    }
    let from_window = req.header("origin").map_or(false, is_own) && req.header("sec-fetch-site") == Some("same-origin");
    if !from_window {
        return send(s, 403, json_type, error_body("pairing can only be done from its own window").as_bytes(), "");
    }
    if !req.header("content-type").map_or(false, is_json) {
        return send(s, 400, json_type, error_body("content-type must be application/json").as_bytes(), "");
    }
    let parsed = std::str::from_utf8(&req.body).map_err(|_| "body is not UTF-8".to_string()).and_then(Json::parse);
    let ticket = match parsed.as_ref().ok().and_then(|b| b.get("ticket")).and_then(Json::as_str) {
        Some(t) => t.to_string(),
        None => return send(s, 400, json_type, error_body("missing \"ticket\"").as_bytes(), ""),
    };
    let Ok(token) = make_token() else { return send(s, 500, json_type, error_body("no random numbers available").as_bytes(), "") };
    let outcome = ctx.pairing().grant(&ticket, token.clone(), Instant::now());
    match outcome {
        Ok(()) => send(s, 200, json_type, format!("{{\"ok\":true,\"token\":{}}}", json::quote(&token)).as_bytes(), ""),
        Err(Refusal::BadTicket) => send(s, 403, json_type, error_body("this window is no longer valid, close it and connect again from the app").as_bytes(), ""),
        Err(Refusal::Expired) => send(s, 403, json_type, error_body("this window has been open too long, close it and connect again from the app").as_bytes(), ""),
        Err(Refusal::TooSoon(ms)) => send(s, 429, json_type, format!("{{\"ok\":false,\"error\":\"connected a moment ago, wait a little\",\"retry_after_ms\":{ms}}}").as_bytes(), ""),
    }
}
