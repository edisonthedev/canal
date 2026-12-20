//! End-to-end tests: each one starts the real `canal.exe` on its own free port and talks to it
//! over a socket, the way a browser or an attacker would.
//!
//! None of these touch the headset. Every request here is either answered by the server itself
//! or rejected before any device is involved, so the suite is safe to run while the headset is
//! in use. Hardware checks live in `scripts/qa.ps1`.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const EXE: &str = env!("CARGO_BIN_EXE_canal");

struct Response {
    status: u16,
    head: String, // lower-cased
    body: String,
}

impl Response {
    fn rejected(&self) -> bool {
        self.status == 400 || self.body.contains("\"ok\":false")
    }
}

fn parse(buf: &[u8]) -> Response {
    let text = String::from_utf8_lossy(buf).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    Response { status, head: head.to_ascii_lowercase(), body: body.to_string() }
}

/// Sends raw bytes and reads until the server closes the connection (status 0 = no reply).
fn exchange(port: u16, request: &[u8]) -> Response {
    let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else { return parse(b"") };
    let _ = s.set_read_timeout(Some(Duration::from_secs(8)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(8)));
    let _ = s.write_all(request);
    // Tell the server nothing more is coming, so a truncated request is answered or dropped
    // at once instead of waiting out its read timeout.
    let _ = s.shutdown(Shutdown::Write);
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    parse(&buf)
}

fn build(method: &str, path: &str, headers: &[(&str, &str)], body: &[u8], port: u16) -> Vec<u8> {
    let mut out = format!("{method} {path} HTTP/1.1\r\n");
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        out += &format!("Host: 127.0.0.1:{port}\r\n");
    }
    for (k, v) in headers {
        out += &format!("{k}: {v}\r\n");
    }
    if !body.is_empty() && !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-length")) {
        out += &format!("Content-Length: {}\r\n", body.len());
    }
    out += "\r\n";
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

struct Service {
    child: Child,
    port: u16,
    token: String,
}

impl Service {
    fn start() -> Service {
        Service::start_with(&[])
    }

    /// Starts a service with extra command-line arguments (for example `--tune` settings).
    fn start_with(extra: &[&str]) -> Service {
        let port = free_port();
        // --no-device: this service cannot open the headset or the THX engine, so nothing a
        // test sends, valid or not, can ever change a real headset's settings.
        let child = Command::new(EXE)
            .args(["--no-device", "--port", &port.to_string()])
            .args(extra)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start canal.exe");
        let mut svc = Service { child, port, token: String::new() };
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let r = exchange(port, &build("GET", "/", &[], b"", port));
            if r.status == 200 {
                svc.token = r.body.split("const TOKEN = \"").nth(1).and_then(|t| t.split('"').next()).unwrap_or("").to_string();
                break;
            }
            assert!(Instant::now() < deadline, "canal did not start serving");
            thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(svc.token.len(), 32, "token not found in the page");
        svc
    }

    fn req(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Response {
        exchange(self.port, &build(method, path, headers, body, self.port))
    }

    fn get(&self, path: &str) -> Response {
        self.req("GET", path, &[], b"")
    }

    fn post_json(&self, path: &str, body: &str) -> Response {
        self.req("POST", path, &[("X-Bridge-Token", &self.token), ("Content-Type", "application/json")], body.as_bytes())
    }

    fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// The service must still be up and still answering after whatever just happened.
    fn assert_healthy(&mut self, after: &str) {
        assert!(self.running(), "canal exited after: {after}");
        let r = self.get("/");
        assert_eq!(r.status, 200, "page not served after: {after}");
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---- smoke ---------------------------------------------------------------------------------

#[test]
fn serves_the_page_with_security_headers() {
    let svc = Service::start();
    let r = svc.get("/");
    assert_eq!(r.status, 200);
    assert!(r.head.contains("content-type: text/html"));
    assert!(r.head.contains("x-content-type-options: nosniff"));
    assert!(r.head.contains("cache-control: no-store"));
    assert!(r.head.contains("x-frame-options: deny"));
    assert!(r.head.contains("content-security-policy: default-src 'none'"));
    assert!(!r.body.contains("__TOKEN__"), "placeholder left in the page");
    assert!(!r.body.contains("https://") && !r.body.contains("http://"), "the page must not load anything from elsewhere");
    assert!(r.head.contains(&format!("content-length: {}", r.body.len())));
}

#[test]
fn every_run_gets_a_different_token() {
    let a = Service::start();
    let b = Service::start();
    assert_ne!(a.token, b.token);
    assert!(a.token.chars().all(|c| c.is_ascii_hexdigit()));
}

#[test]
fn a_second_copy_refuses_to_start_on_the_same_port() {
    let svc = Service::start();
    let mut second = Command::new(EXE).args(["--no-device", "--port", &svc.port.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(s) = second.try_wait().unwrap() {
            break s;
        }
        assert!(Instant::now() < deadline, "second copy kept running");
        thread::sleep(Duration::from_millis(50));
    };
    assert!(!status.success());
    assert_eq!(svc.get("/").status, 200, "the first copy must be unaffected");
}

#[test]
fn bad_command_lines_are_refused_quickly() {
    for args in [
        vec!["--port"], vec!["--port", "80"], vec!["--port", "abc"], vec!["--port", "70000"], vec!["--bogus"], vec!["x", "y", "z"],
        // Tuning: a missing value, an unknown name, values outside the safe range, a repeat, and junk.
        vec!["--tune"], vec!["--tune", "slider_ms"], vec!["--tune", "nope=1"], vec!["--tune", "slider_ms=0"], vec!["--tune", "slider_ms=39"],
        vec!["--tune", "hid_ms=1"], vec!["--tune", "spatial_ms=399"], vec!["--tune", "changes_per_second=25"], vec!["--tune", "changes_per_second=0"],
        vec!["--tune", "slider_ms=100", "--tune", "slider_ms=100"], vec!["--tune", "slider_ms=-5"], vec!["--tune", "slider_ms=1e2"],
        // Pairing: exactly one well-formed origin, or Canal does not start.
        vec!["--allow-origin"], vec!["--allow-origin", "*"], vec!["--allow-origin", "null"], vec!["--allow-origin", "http://evil.example"],
        vec!["--allow-origin", "https://app.example/path"], vec!["--allow-origin", "https://app.example/"], vec!["--allow-origin", "https://*.example"],
        vec!["--allow-origin", "https://a.example", "--allow-origin", "https://b.example"],
    ] {
        let out = Command::new(EXE).args(&args).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap();
        assert_eq!(out.code(), Some(2), "args {args:?}");
    }
}

#[test]
fn quit_stops_the_service_cleanly() {
    let mut svc = Service::start();
    let r = svc.post_json("/api/quit", "{}");
    assert_eq!(r.status, 200);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = svc.child.try_wait().unwrap() {
            assert!(status.success(), "should exit with success");
            break;
        }
        assert!(Instant::now() < deadline, "service did not stop after /api/quit");
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn no_device_mode_really_cannot_reach_the_headset() {
    // The safety net for every other test here. A perfectly valid request that would change the
    // volume if a headset were reachable must be refused, and so must every read.
    let mut svc = Service::start();
    for body in ["{\"id\":\"volume\",\"value\":1}", "{\"id\":\"mute\",\"value\":true}", "{\"id\":\"sidetone\",\"value\":100}", "{\"id\":\"auto_off_minutes\",\"value\":30}", "{\"id\":\"preset\",\"value\":\"Game Mode\"}", "{\"id\":\"eq\",\"value\":[0,0,0,0,0,0,0,0,0,0]}"] {
        let r = svc.post_json("/api/set", body);
        assert!(r.body.contains("\"ok\":false"), "{body} was applied: {}", r.body);
        // After three refusals in a row the governor also pauses the engine for a few seconds.
        // Either answer means the request was stopped before any device.
        assert!(r.body.contains("switched off") || r.body.contains("resting"), "{body}: expected a refusal, got {}", r.body);
        thread::sleep(Duration::from_millis(1100)); // the headset-setting rate limit is checked first
    }
    let tok = svc.token.clone();
    let battery = svc.req("GET", "/api/battery", &[("X-Bridge-Token", &tok)], b"");
    assert!(battery.body.contains("switched off") || battery.body.contains("\"error\""), "{}", battery.body);
    svc.assert_healthy("device-off requests");
}

// ---- pacing --------------------------------------------------------------------------------

/// Reads `settle_ms` for one control out of the /api/controls reply (a flat JSON array).
fn settle_ms_of(svc: &Service, id: &str) -> u64 {
    let tok = svc.token.clone();
    let body = svc.req("GET", "/api/controls", &[("X-Bridge-Token", &tok)], b"").body;
    let at = body.find(&format!("\"id\":\"{id}\"")).unwrap_or_else(|| panic!("{id} not in {body}"));
    let tail = &body[at..];
    let end = tail.find('}').unwrap();
    number_after(&tail[..end], "settle_ms").unwrap_or_else(|| panic!("no settle_ms for {id} in {}", &tail[..end]))
}

#[test]
fn tuning_changes_what_is_in_effect_and_nothing_else() {
    // Defaults first, then a copy started with some values adjusted within their ranges.
    let plain = Service::start();
    assert_eq!(settle_ms_of(&plain, "spatial"), 800);
    assert_eq!(settle_ms_of(&plain, "bass_boost"), 500);
    assert_eq!(settle_ms_of(&plain, "volume"), 80);
    let mut tuned = Service::start_with(&["--tune", "spatial_ms=1500", "--tune", "switch_ms=300", "--tune", "slider_ms=100"]);
    assert_eq!(settle_ms_of(&tuned, "spatial"), 1500);
    assert_eq!(settle_ms_of(&tuned, "bass_boost"), 300);
    assert_eq!(settle_ms_of(&tuned, "volume"), 100);
    assert_eq!(settle_ms_of(&tuned, "preset"), 1000, "untouched values keep their defaults");
    // The tuned value is the one enforced, not just reported.
    let first = tuned.post_json("/api/set", "{\"id\":\"spatial\",\"value\":true}");
    assert!(first.body.contains("switched off"), "{}", first.body);
    thread::sleep(Duration::from_millis(900)); // past the default 800 ms, inside the tuned 1500 ms
    let early = tuned.post_json("/api/set", "{\"id\":\"spatial\",\"value\":false}");
    assert_eq!(early.status, 429, "{}", early.body);
    tuned.assert_healthy("tuned limits");
}

#[test]
fn nothing_a_client_can_send_changes_the_limits() {
    let mut svc = Service::start();
    for (path, body) in [("/api/tune", "{\"spatial_ms\":400}"), ("/api/limits", "{}"), ("/api/set", "{\"id\":\"spatial_ms\",\"value\":400}"), ("/api/set", "{\"id\":\"tune\",\"value\":\"spatial_ms=400\"}")] {
        let r = svc.post_json(path, body);
        assert!(r.status == 404 || r.rejected(), "{path} {body}: {} {}", r.status, r.body);
    }
    assert_eq!(settle_ms_of(&svc, "spatial"), 800, "limits are fixed at start-up");
    svc.assert_healthy("limits are not reachable");
}

#[test]
fn a_control_is_not_touched_again_until_it_has_settled() {
    let mut svc = Service::start();
    // Accepted, then stopped at the device switch: this shows the governor let it through.
    let first = svc.post_json("/api/set", "{\"id\":\"spatial\",\"value\":true}");
    assert_eq!(first.status, 200, "{}", first.body);
    assert!(first.body.contains("switched off"), "{}", first.body);
    // The same control straight away: asked to wait, and told for how long.
    let again = svc.post_json("/api/set", "{\"id\":\"spatial\",\"value\":false}");
    assert_eq!(again.status, 429, "{}", again.body);
    assert!(again.body.contains("\"ok\":false") && again.body.contains("still applying"), "{}", again.body);
    let ms: u64 = again.body.split("\"retry_after_ms\":").nth(1).and_then(|r| r.trim_end_matches('}').parse().ok()).unwrap_or(0);
    assert!((1..=801).contains(&ms), "retry_after_ms was {ms}: {}", again.body);
    // Another control is not held up by it.
    let other = svc.post_json("/api/set", "{\"id\":\"bass_boost\",\"value\":true}");
    assert_eq!(other.status, 200, "{}", other.body);
    // Waiting as long as it said is enough.
    thread::sleep(Duration::from_millis(ms));
    let later = svc.post_json("/api/set", "{\"id\":\"spatial\",\"value\":false}");
    assert_eq!(later.status, 200, "{}", later.body);
    svc.assert_healthy("grace time");
}

#[test]
fn the_equalizer_reset_is_paced_too() {
    let mut svc = Service::start();
    let first = svc.post_json("/api/eq_reset", "{\"id\":\"eq\"}");
    assert_eq!(first.status, 200, "{}", first.body);
    assert!(first.body.contains("switched off"), "{}", first.body);
    for _ in 0..5 {
        let again = svc.post_json("/api/eq_reset", "{\"id\":\"eq\"}");
        assert_eq!(again.status, 429, "{}", again.body);
    }
    svc.assert_healthy("eq reset spam");
}

/// Reads the number that follows `"key":` in a flat reply.
fn number_after(body: &str, key: &str) -> Option<u64> {
    let tail = body.split(&format!("\"{key}\":")).nth(1)?;
    tail.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
}

#[test]
fn hammering_climbs_the_ladder_to_a_hold_and_recovers() {
    // Thresholds at their lowest so the climb takes seconds. Only headset settings are sent: their
    // refusal by --no-device does not count as an engine failure, so the engine never rests.
    let mut svc = Service::start_with(&["--tune", "hid_ms=600", "--tune", "warm_at=10", "--tune", "hot_at=16", "--tune", "hold_at=24", "--tune", "warm_gap_ms=600", "--tune", "hot_gap_ms=1200", "--tune", "hold_s=3", "--tune", "cool_per_min=30"]);
    let bodies = ["{\"id\":\"sidetone\",\"value\":10}", "{\"id\":\"auto_off\",\"value\":true}", "{\"id\":\"auto_off_minutes\",\"value\":30}"];
    let quiet = svc.post_json("/api/set", bodies[0]);
    assert!(!quiet.body.contains("pace"), "nothing to report in ordinary use: {}", quiet.body);

    let started = Instant::now();
    let mut seen = Vec::new();
    let mut next = 1;
    while seen.last() != Some(&3) {
        assert!(started.elapsed() < Duration::from_secs(40), "never held; levels seen: {seen:?}");
        let r = svc.post_json("/api/set", bodies[next % bodies.len()]);
        if let Some(level) = number_after(&r.body, "level") {
            if seen.last() != Some(&level) {
                seen.push(level);
            }
        }
        if r.status == 429 {
            thread::sleep(Duration::from_millis(number_after(&r.body, "retry_after_ms").expect("says how long")));
        } else {
            next += 1;
        }
    }
    assert_eq!(seen.first(), Some(&1), "{seen:?}");
    assert!(seen.contains(&2), "{seen:?}");

    // Held: every control, sliders too, and told how long.
    let refused = svc.post_json("/api/set", "{\"id\":\"volume\",\"value\":10}");
    assert_eq!(refused.status, 429, "{}", refused.body);
    assert_eq!(number_after(&refused.body, "level"), Some(3), "{}", refused.body);
    let ms = number_after(&refused.body, "retry_after_ms").expect("says how long");
    assert!((1..=3001).contains(&ms), "{ms}");
    thread::sleep(Duration::from_millis(ms));
    assert_eq!(svc.post_json("/api/set", bodies[0]).status, 200, "usable again after the hold");
    svc.assert_healthy("the ladder");
}

#[test]
fn bad_requests_do_not_use_up_a_controls_grace_time() {
    let mut svc = Service::start();
    for _ in 0..30 {
        let r = svc.post_json("/api/set", "{\"id\":\"spatial\",\"value\":\"sideways\"}");
        assert_eq!(r.status, 200, "{}", r.body);
        assert!(r.body.contains("expected true or false"), "{}", r.body);
    }
    // The real request that follows is judged on its own, not refused because of the junk.
    let real = svc.post_json("/api/set", "{\"id\":\"spatial\",\"value\":true}");
    assert_eq!(real.status, 200, "{}", real.body);
    assert!(real.body.contains("switched off"), "{}", real.body);
    svc.assert_healthy("junk before a real request");
}

// ---- who may call it -----------------------------------------------------------------------

#[test]
fn the_api_needs_the_right_token() {
    let mut svc = Service::start();
    let wrong = "0".repeat(32);
    let almost = {
        let mut t = svc.token.clone().into_bytes();
        let last = t.len() - 1;
        t[last] = if t[last] == b'0' { b'1' } else { b'0' };
        String::from_utf8(t).unwrap()
    };
    for path in ["/api/controls", "/api/state", "/api/battery"] {
        for headers in [vec![], vec![("X-Bridge-Token", wrong.as_str())], vec![("X-Bridge-Token", almost.as_str())], vec![("X-Bridge-Token", "")], vec![("X-Bridge-Token", "short")]] {
            assert_eq!(svc.req("GET", path, &headers, b"").status, 401, "{path} {headers:?}");
        }
        // The token is only accepted in the header, never in the address or a cookie.
        assert_eq!(svc.get(&format!("{path}?token={}", svc.token)).status, 401);
        assert_eq!(svc.req("GET", path, &[("Cookie", &format!("token={}", svc.token))], b"").status, 401);
    }
    for path in ["/api/set", "/api/eq_reset", "/api/apply", "/api/quit"] {
        let r = svc.req("POST", path, &[("Content-Type", "application/json")], b"{\"id\":\"volume\",\"value\":1}");
        assert_eq!(r.status, 401, "{path}");
    }
    svc.assert_healthy("unauthenticated calls, including /api/quit");
}

#[test]
fn only_this_server_may_be_addressed() {
    let mut svc = Service::start();
    let p = svc.port;
    for ok in [format!("127.0.0.1:{p}"), format!("localhost:{p}"), format!("LOCALHOST:{p}")] {
        assert_eq!(svc.req("GET", "/", &[("Host", &ok)], b"").status, 200, "{ok}");
    }
    for bad in [
        format!("127.0.0.1:{}", p.wrapping_add(1)),
        "127.0.0.1".to_string(),
        format!("[::1]:{p}"),
        format!("evil.example:{p}"),
        format!("127.0.0.1:{p}.evil.example"),
        format!("127.0.0.1.evil.example:{p}"),
        format!("127.0.0.1:{p}x"),
        String::new(),
    ] {
        assert_eq!(svc.req("GET", "/", &[("Host", &bad)], b"").status, 421, "Host {bad:?}");
    }
    // No Host header at all.
    assert_eq!(exchange(p, b"GET / HTTP/1.0\r\n\r\n").status, 421);
    assert_eq!(exchange(p, b"GET / HTTP/1.1\r\n\r\n").status, 421);
    svc.assert_healthy("host checks");
}

#[test]
fn two_host_headers_are_refused() {
    // A proxy and a server can disagree about which one counts; refusing is the safe answer.
    let svc = Service::start();
    let p = svc.port;
    let ok_then_evil = format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nHost: evil.example\r\n\r\n");
    let evil_then_ok = format!("GET / HTTP/1.1\r\nHost: evil.example\r\nHost: 127.0.0.1:{p}\r\n\r\n");
    assert_eq!(exchange(p, ok_then_evil.as_bytes()).status, 400);
    assert_eq!(exchange(p, evil_then_ok.as_bytes()).status, 400);
}

#[test]
fn foreign_origins_and_cross_site_fetches_are_refused() {
    let mut svc = Service::start();
    let p = svc.port;
    let tok = svc.token.clone();
    for ok in [format!("http://127.0.0.1:{p}"), format!("http://localhost:{p}")] {
        let r = svc.req("GET", "/api/battery", &[("X-Bridge-Token", &tok), ("Origin", &ok), ("Sec-Fetch-Site", "same-origin")], b"");
        assert_ne!(r.status, 403, "{ok}");
        assert_ne!(r.status, 401, "{ok}");
    }
    for bad in ["null", "http://evil.example", "https://127.0.0.1", &format!("https://127.0.0.1:{p}"), &format!("http://127.0.0.1:{}", p.wrapping_add(1)), &format!("http://127.0.0.1:{p}.evil.example"), "file://"] {
        assert_eq!(svc.req("GET", "/", &[("Origin", bad)], b"").status, 403, "Origin {bad:?}");
    }
    for site in ["cross-site", "same-site", "bogus", ""] {
        assert_eq!(svc.req("GET", "/", &[("Sec-Fetch-Site", site)], b"").status, 403, "Sec-Fetch-Site {site:?}");
    }
    for site in ["same-origin", "none"] {
        assert_eq!(svc.req("GET", "/", &[("Sec-Fetch-Site", site)], b"").status, 200, "Sec-Fetch-Site {site}");
    }
    svc.assert_healthy("origin checks");
}

#[test]
fn nothing_ever_grants_cross_origin_access() {
    let mut svc = Service::start();
    let tok = svc.token.clone();
    let probes = [
        svc.req("OPTIONS", "/api/set", &[("Origin", "http://evil.example"), ("Access-Control-Request-Method", "POST")], b""),
        svc.req("OPTIONS", "/", &[], b""),
        svc.req("GET", "/", &[], b""),
        svc.req("GET", "/api/battery", &[("X-Bridge-Token", &tok)], b""),
        svc.req("GET", "/nope", &[], b""),
        svc.req("GET", "/api/state", &[], b""),
    ];
    for r in &probes {
        assert!(!r.head.contains("access-control-"), "CORS header on a {} response", r.status);
        assert!(!r.head.contains("\r\nserver:") && !r.head.contains("\nserver:"), "server banner leaked");
    }
    assert_eq!(probes[0].status, 403, "a preflight from a foreign origin must fail");
    svc.assert_healthy("CORS probes");
}

#[test]
fn only_the_expected_methods_work() {
    let mut svc = Service::start();
    let tok = svc.token.clone();
    for m in ["POST", "PUT", "DELETE", "PATCH", "OPTIONS", "HEAD", "TRACE", "CONNECT", "get", "GeT", "PROPFIND", "X"] {
        let r = svc.req(m, "/", &[], b"");
        assert!(r.status == 405 || r.status == 400, "{m} / -> {}", r.status);
    }
    for m in ["PUT", "DELETE", "PATCH", "HEAD", "TRACE"] {
        for path in ["/api/set", "/api/state", "/api/quit"] {
            let r = svc.req(m, path, &[("X-Bridge-Token", &tok)], b"");
            assert!(r.status == 405 || r.status == 400, "{m} {path} -> {}", r.status);
        }
    }
    assert_eq!(svc.req("GET", "/api/set", &[("X-Bridge-Token", &tok)], b"").status, 405, "reading /api/set is not allowed");
    svc.assert_healthy("odd methods");
}

#[test]
fn odd_paths_find_nothing() {
    let mut svc = Service::start();
    let tok = svc.token.clone();
    for path in ["//", "/./", "/index.html", "/%2e%2e/", "/%2E%2E%2Fapi%2Fstate", "/api", "/api/", "/API/state", "/api/state/", "/api/state%00", "/api/../", "/api/state/..", "/\\", "/%00", "/a/b/c/d", "/robots.txt", "/.git/config", "/..%5c..%5cwindows%5cwin.ini"] {
        let r = svc.req("GET", path, &[("X-Bridge-Token", &tok)], b"");
        assert!(r.status == 404 || r.status == 400 || r.status == 405, "GET {path} -> {}", r.status);
    }
    let long = format!("/{}", "a".repeat(9000));
    let r = svc.get(&long);
    assert!(matches!(r.status, 400 | 413 | 404 | 0), "9 KB path -> {}", r.status);
    // Absolute-form request targets are not served.
    assert_eq!(exchange(svc.port, format!("GET http://evil.example/ HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n", svc.port).as_bytes()).status, 400);
    assert_eq!(svc.get("/favicon.ico").status, 204);
    svc.assert_healthy("odd paths");
}

// ---- malformed and hostile requests --------------------------------------------------------

#[test]
fn headers_over_the_limit_are_refused() {
    let mut svc = Service::start();
    let port = svc.port;
    let padded = |pad: usize| format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Pad: {}\r\n\r\n", "a".repeat(pad));
    assert_eq!(exchange(port, padded(7_900).as_bytes()).status, 200);
    for over in [8_200, 8_600, 9_000] {
        let status = exchange(port, padded(over).as_bytes()).status;
        assert!(status == 413 || status == 0, "{over} bytes of padding -> {status}");
    }
    svc.assert_healthy("long headers");
}

#[test]
fn garbage_does_not_hurt_it() {
    let mut svc = Service::start();
    let p = svc.port;
    let mut cases: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"\r\n\r\n".to_vec(),
        b"\n\n".to_vec(),
        b"GET\r\n\r\n".to_vec(),
        b"GET /\r\n\r\n".to_vec(),
        b"GET / \r\n\r\n".to_vec(),
        b"GET / HTTP/2\r\nHost: x\r\n\r\n".to_vec(),
        b"GET / HTTP/1.1\nHost: 127.0.0.1\n\n".to_vec(),
        b"\x00\x00\x00\x00".to_vec(),
        b"\xff\xfe\xfd\xfc\xfb".to_vec(),
        b"GET / HTTP/1.1\r\nHost\r\n\r\n".to_vec(),
        b"GET / HTTP/1.1\r\n: nothing\r\n\r\n".to_vec(),
        b"GET /\x00 HTTP/1.1\r\nHost: x\r\n\r\n".to_vec(),
        b"POST /api/set HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\n\xff\xfe\xfd\xfc\xfb".to_vec(),
        b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nX: \xff\xfe\r\n\r\n".to_vec(),
        format!("GET / HTTP/1.1\r\n{}\r\n\r\n", "X-Pad: aaaaaaaaaaaaaaaa\r\n".repeat(600)).into_bytes(), // headers far over 8 KB
        format!("GET /{} HTTP/1.1\r\nHost: x\r\n\r\n", "a".repeat(20_000)).into_bytes(),
        vec![b'A'; 50_000],
        format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\n\r\nGET / HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\n\r\n").into_bytes(), // pipelined
    ];
    // A few hundred deterministic random byte strings as well.
    let mut x: u64 = 0x1234_5678_9ABC_DEF1;
    for _ in 0..200 {
        let mut v = Vec::new();
        for _ in 0..(x % 300) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            v.push(x as u8);
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        cases.push(v);
    }
    for (i, c) in cases.iter().enumerate() {
        let r = exchange(p, c);
        assert!(r.status != 200 || c.starts_with(b"GET / HTTP/1.1\r\nHost: 127.0.0.1"), "case {i} was answered with 200");
        assert!(r.status < 500, "case {i} produced a server error {}", r.status);
        assert!(svc.running(), "canal died on case {i}: {:?}", String::from_utf8_lossy(&c[..c.len().min(60)]));
    }
    svc.assert_healthy("garbage requests");
}

#[test]
fn body_and_length_rules_hold() {
    let mut svc = Service::start();
    let tok = svc.token.clone();
    let h = [("X-Bridge-Token", tok.as_str()), ("Content-Type", "application/json")];
    // Exactly at the limit is read (and judged on its content); one byte over is refused.
    let core = "{\"id\":\"nope\",\"value\":0}";
    let at_limit = format!("{core}{}", " ".repeat(4096 - core.len()));
    assert_eq!(at_limit.len(), 4096);
    let r = svc.req("POST", "/api/set", &h, at_limit.as_bytes());
    assert_eq!(r.status, 200);
    assert!(r.rejected());
    assert_eq!(svc.req("POST", "/api/set", &h, format!("{at_limit} ").as_bytes()).status, 413);
    for cl in ["99999999999999999999", "-1", "abc", "1e3", "0x10", "5, 5", " ", "4097"] {
        let r = exchange(svc.port, &build("POST", "/api/set", &[("X-Bridge-Token", &tok), ("Content-Type", "application/json"), ("Content-Length", cl)], b"{}", svc.port));
        assert!(r.status == 400 || r.status == 413 || r.status == 408 || r.status == 0, "Content-Length {cl:?} -> {}", r.status);
    }
    // Two Content-Length headers are a smuggling classic.
    let dup = format!("POST /api/set HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Bridge-Token: {tok}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nContent-Length: 40\r\n\r\n{{}}", svc.port);
    assert_eq!(exchange(svc.port, dup.as_bytes()).status, 400);
    // Chunked bodies are not supported and must not be half-read.
    let chunked = format!("POST /api/set HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Bridge-Token: {tok}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{{}}\r\n0\r\n\r\n", svc.port);
    assert_eq!(exchange(svc.port, chunked.as_bytes()).status, 400);
    svc.assert_healthy("length rules");
}

#[test]
fn a_body_that_never_arrives_does_not_hang_the_server() {
    let mut svc = Service::start();
    let tok = svc.token.clone();
    let started = Instant::now();
    // Promises 100 bytes, sends 10, then waits.
    let mut s = TcpStream::connect(("127.0.0.1", svc.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let head = format!("POST /api/set HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Bridge-Token: {tok}\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n0123456789", svc.port);
    s.write_all(head.as_bytes()).unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    assert!(started.elapsed() < Duration::from_secs(8), "server held the connection for {:?}", started.elapsed());
    svc.assert_healthy("stalled body");
}

#[test]
fn json_content_type_is_enforced() {
    let mut svc = Service::start();
    let tok = svc.token.clone();
    for ct in ["text/plain", "application/x-www-form-urlencoded", "multipart/form-data", "application/jsonp", "application/json-patch+json", "application/xjson", ""] {
        let headers: Vec<(&str, &str)> = if ct.is_empty() { vec![("X-Bridge-Token", &tok)] } else { vec![("X-Bridge-Token", &tok), ("Content-Type", ct)] };
        assert_eq!(svc.req("POST", "/api/set", &headers, b"{\"id\":\"nope\",\"value\":1}").status, 400, "Content-Type {ct:?}");
    }
    for ct in ["application/json", "Application/JSON", "application/json; charset=utf-8"] {
        let r = svc.req("POST", "/api/set", &[("X-Bridge-Token", &tok), ("Content-Type", ct)], b"{\"id\":\"nope\",\"value\":1}");
        assert_eq!(r.status, 200, "Content-Type {ct:?}");
    }
    svc.assert_healthy("content types");
}

#[test]
fn bad_json_and_bad_fields_are_all_refused() {
    let mut svc = Service::start();
    let deep = "[".repeat(3000);
    let bodies = [
        "", "{", "}", "[]", "null", "true", "\"x\"", "12", "{}", "{\"id\":1}", "{\"id\":null}", "{\"id\":[]}", "{\"id\":\"volume\"}", "{\"value\":1}",
        "{\"id\":\"nope\",\"value\":1}", "{\"id\":\"\",\"value\":1}", "{\"id\":\"../../etc\",\"value\":1}", "{\"id\":\"volume\\u0000\",\"value\":1}",
        "{\"id\":\"volume\",\"value\":1}garbage", "{\"id\":\"volume\",\"value\":1,}", "{'id':'volume'}", "{\"id\":\"volume\",\"value\":NaN}",
        "{\"id\":\"volume\",\"value\":Infinity}", "{\"id\":\"volume\",\"value\":1e999}", "{\"id\":\"volume\",\"value\":-1e999}",
        &deep, "{\"id\":\"eq\",\"value\":[1,2,3]}", "{\"id\":\"eq\",\"value\":\"x\"}", "{\"id\":\"preset\",\"value\":\"../../x\"}", "{\"id\":\"preset\",\"value\":[1]}",
    ];
    for (i, b) in bodies.iter().enumerate() {
        let r = svc.post_json("/api/set", b);
        assert!(r.rejected(), "body {i} {b:?} was not refused: {} {}", r.status, r.body);
        assert!(r.status < 500);
        assert!(svc.running(), "canal died on body {i}");
        if i % 10 == 9 {
            thread::sleep(Duration::from_millis(1100)); // stay under the change-rate limit
        }
    }
    for body in ["", "{}", "{\"id\":5}", "{\"id\":\"volume\"}", "{\"id\":\"nope\"}"] {
        assert!(svc.post_json("/api/eq_reset", body).rejected(), "eq_reset {body:?}");
    }
    svc.assert_healthy("malformed json");
}

#[test]
fn out_of_range_values_never_reach_the_engine() {
    let mut svc = Service::start();
    // A fresh service has not loaded the THX engine yet. Loading it takes seconds, so a quick
    // refusal shows the value was checked first, without touching the audio device.
    let t = Instant::now();
    let r = svc.post_json("/api/set", "{\"id\":\"volume\",\"value\":999}");
    let took = t.elapsed();
    assert!(r.body.contains("\"ok\":false"), "{}", r.body);
    assert!(r.body.contains("between"), "expected a range message, got {}", r.body);
    assert!(took < Duration::from_millis(1200), "refusing a bad value took {took:?}: the engine was probably loaded first");
    svc.assert_healthy("out of range value");
}

// ---- load and abuse of the connection handling ---------------------------------------------

#[test]
fn many_clients_at_once_all_get_answers() {
    let mut svc = Service::start();
    let (port, tok) = (svc.port, svc.token.clone());
    let workers: Vec<_> = (0..6)
        .map(|n| {
            let tok = tok.clone();
            thread::spawn(move || {
                let mut bad = 0;
                for i in 0..150 {
                    let r = if i % 2 == 0 { exchange(port, &build("GET", "/", &[], b"", port)) } else { exchange(port, &build("GET", "/api/state", &[("X-Bridge-Token", &format!("{n}{tok}"))], b"", port)) };
                    let want = if i % 2 == 0 { 200 } else { 401 };
                    if r.status != want {
                        bad += 1;
                    }
                }
                bad
            })
        })
        .collect();
    let failures: i32 = workers.into_iter().map(|w| w.join().unwrap()).sum();
    assert_eq!(failures, 0, "some requests were answered wrongly or dropped");
    svc.assert_healthy("900 parallel requests");
}

#[test]
fn connections_that_open_and_vanish_are_harmless() {
    let mut svc = Service::start();
    for i in 0..600 {
        if let Ok(mut s) = TcpStream::connect(("127.0.0.1", svc.port)) {
            match i % 4 {
                0 => {}
                1 => {
                    let _ = s.write_all(b"GET / HT");
                }
                2 => {
                    let _ = s.write_all(b"POST /api/set HTTP/1.1\r\nContent-Length: 50\r\n\r\n{");
                }
                _ => {
                    let _ = s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n");
                    let _ = s.shutdown(Shutdown::Both);
                }
            }
        }
    }
    thread::sleep(Duration::from_millis(500));
    svc.assert_healthy("600 abandoned connections");
}

#[test]
fn idle_connection_flood_does_not_lock_it_up() {
    let mut svc = Service::start();
    let held: Vec<TcpStream> = (0..60).filter_map(|_| TcpStream::connect(("127.0.0.1", svc.port)).ok()).collect();
    assert!(svc.running());
    // The idle sockets hold the connection slots until their read timeout. After that the
    // service must answer again without being restarted.
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if svc.get("/").status == 200 {
            break;
        }
        assert!(Instant::now() < deadline, "still not answering 12 s after an idle flood");
        thread::sleep(Duration::from_millis(250));
    }
    drop(held);
    svc.assert_healthy("idle flood");
}

#[test]
fn a_slow_drip_client_is_cut_off() {
    // Slowloris: a client that sends one byte at a time, fast enough never to hit the per-read
    // timeout, must not be able to keep a connection slot for ever.
    let mut svc = Service::start();
    let port = svc.port;
    let started = Instant::now();
    let dripper = thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_nodelay(true).ok();
        for b in b"GET / HTTP/1.1\r\nHost: 127.0.0.1:1\r\nX-Slow: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" {
            if s.write_all(&[*b]).is_err() {
                return started.elapsed(); // the server hung up on us
            }
            thread::sleep(Duration::from_millis(250));
            if started.elapsed() > Duration::from_secs(25) {
                break;
            }
        }
        started.elapsed()
    });
    let held_for = dripper.join().unwrap();
    assert!(held_for < Duration::from_secs(12), "a one-byte-at-a-time client held a connection for {held_for:?}");
    svc.assert_healthy("slow drip");
}

#[test]
fn eight_slow_clients_do_not_starve_a_real_one_for_long() {
    let mut svc = Service::start();
    let port = svc.port;
    let drippers: Vec<_> = (0..8)
        .map(|_| {
            thread::spawn(move || {
                let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
                let t = Instant::now();
                while t.elapsed() < Duration::from_secs(14) {
                    if s.write_all(b"X").is_err() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(300));
                }
            })
        })
        .collect();
    thread::sleep(Duration::from_millis(500));
    let deadline = Instant::now() + Duration::from_secs(14);
    let mut served = false;
    while Instant::now() < deadline {
        if svc.get("/").status == 200 {
            served = true;
            break;
        }
        thread::sleep(Duration::from_millis(300));
    }
    for d in drippers {
        let _ = d.join();
    }
    assert!(served, "a real client was never served while 8 slow clients held the slots");
    svc.assert_healthy("8 slow clients");
}

// ---- pairing -------------------------------------------------------------------------------

const APP: &str = "https://app.example";
const APP_ENCODED: &str = "https%3A%2F%2Fapp.example";
/// What a browser sends when a script opens a new window at a cross-site address.
const NAVIGATION: [(&str, &str); 3] = [("Sec-Fetch-Site", "cross-site"), ("Sec-Fetch-Mode", "navigate"), ("Sec-Fetch-Dest", "document")];

fn paired_service() -> Service {
    Service::start_with(&["--allow-origin", APP])
}

fn between(text: &str, start: &str) -> String {
    text.split(start).nth(1).and_then(|t| t.split('"').next()).unwrap_or("").to_string()
}

fn open_window(svc: &Service) -> Response {
    svc.req("GET", &format!("/pair?origin={APP_ENCODED}"), &NAVIGATION, b"")
}

/// The request the pairing window itself makes when "Allow" is clicked.
fn grant(svc: &Service, ticket: &str) -> Response {
    let own = format!("http://127.0.0.1:{}", svc.port);
    let body = format!("{{\"ticket\":\"{ticket}\"}}");
    svc.req("POST", "/pair/grant", &[("Origin", &own), ("Sec-Fetch-Site", "same-origin"), ("Content-Type", "application/json")], body.as_bytes())
}

/// Goes through the whole pairing and returns the app token.
fn pair(svc: &Service) -> String {
    let ticket = between(&open_window(svc).body, "TICKET = \"");
    let r = grant(svc, &ticket);
    assert_eq!(r.status, 200, "{}", r.body);
    let token = between(&r.body, "\"token\":\"");
    assert_eq!(token.len(), 32, "{}", r.body);
    token
}

/// A request as the paired web page would make it.
fn from_origin(svc: &Service, origin: &str, method: &str, path: &str, token: &str, body: &str) -> Response {
    let mut headers = vec![("Origin", origin), ("Sec-Fetch-Site", "cross-site"), ("X-Bridge-Token", token)];
    if method == "POST" {
        headers.push(("Content-Type", "application/json"));
    }
    svc.req(method, path, &headers, body.as_bytes())
}

fn app(svc: &Service, method: &str, path: &str, token: &str, body: &str) -> Response {
    from_origin(svc, APP, method, path, token, body)
}

fn grants_the_app(r: &Response) -> bool {
    r.head.contains(&format!("access-control-allow-origin: {APP}\r\n"))
}

#[test]
fn pairing_does_not_exist_unless_asked_for() {
    let mut svc = Service::start();
    assert_eq!(open_window(&svc).status, 404);
    assert_eq!(grant(&svc, "00000000000000000000000000000000").status, 404);
    let tok = svc.token.clone();
    for r in [app(&svc, "GET", "/api/battery", &tok, ""), svc.req("OPTIONS", "/api/set", &[("Origin", APP), ("Access-Control-Request-Method", "POST")], b"")] {
        assert_eq!(r.status, 403, "{}", r.body);
        assert!(!r.head.contains("access-control-"), "CORS granted with pairing off");
    }
    svc.assert_healthy("pairing off");
}

#[test]
fn the_pairing_window_opens_only_for_the_allowed_site_by_navigation() {
    let mut svc = paired_service();
    let ok = open_window(&svc);
    assert_eq!(ok.status, 200, "{}", ok.body);
    assert_eq!(between(&ok.body, "TICKET = \"").len(), 32);
    assert_eq!(between(&ok.body, "ORIGIN = \""), APP);
    assert!(ok.head.contains("x-frame-options: deny") && ok.head.contains("frame-ancestors 'none'"), "the window must not be framed");
    assert!(!ok.head.contains("access-control-"), "no page may read the window");
    assert!(!ok.body.contains(&svc.token), "the window must not carry the page token");

    for query in ["/pair", "/pair?origin=", "/pair?origin=https%3A%2F%2Fevil.example", "/pair?origin=https%3A%2F%2Fapp.example%2F", "/pair?origin=https%3A%2F%2Fapp.example&x=1", "/pair?x=1&origin=https%3A%2F%2Fapp.example", "/pair?origin=%zz"] {
        let r = svc.req("GET", query, &NAVIGATION, b"");
        assert_eq!(r.status, 403, "{query}");
    }
    let path = format!("/pair?origin={APP_ENCODED}");
    let refused: [&[(&str, &str)]; 5] = [
        &[],                                                                                         // no fetch metadata
        &[("Sec-Fetch-Mode", "navigate"), ("Sec-Fetch-Dest", "iframe")],                             // framed
        &[("Sec-Fetch-Mode", "cors"), ("Sec-Fetch-Dest", "empty")],                                  // fetched by script
        &[("Sec-Fetch-Mode", "no-cors"), ("Sec-Fetch-Dest", "image")],                               // loaded as a picture
        &[("Sec-Fetch-Mode", "navigate"), ("Sec-Fetch-Dest", "document"), ("Origin", APP)],          // a form post style request
    ];
    for headers in refused {
        assert_eq!(svc.req("GET", &path, headers, b"").status, 403, "{headers:?}");
    }
    let mut wrong_host = NAVIGATION.to_vec();
    wrong_host.push(("Host", "evil.example"));
    assert_eq!(svc.req("GET", &path, &wrong_host, b"").status, 421);
    assert_eq!(svc.req("POST", &path, &[], b"").status, 405);
    svc.assert_healthy("pairing window rules");
}

#[test]
fn only_the_window_itself_can_turn_its_ticket_into_a_token_and_only_once() {
    let mut svc = paired_service();
    let ticket = between(&open_window(&svc).body, "TICKET = \"");
    let body = format!("{{\"ticket\":\"{ticket}\"}}");
    let own = format!("http://127.0.0.1:{}", svc.port);
    let attempts: [&[(&str, &str)]; 5] = [
        &[("Origin", APP), ("Sec-Fetch-Site", "cross-site"), ("Content-Type", "application/json")], // the app page itself
        &[("Origin", "https://evil.example"), ("Sec-Fetch-Site", "cross-site"), ("Content-Type", "application/json")],
        &[("Content-Type", "application/json")], // no Origin at all
        &[("Origin", &own), ("Sec-Fetch-Site", "cross-site"), ("Content-Type", "application/json")],
        &[("Origin", &own), ("Sec-Fetch-Site", "same-origin"), ("Content-Type", "text/plain")],
    ];
    for headers in attempts {
        let r = svc.req("POST", "/pair/grant", headers, body.as_bytes());
        assert!(r.status == 403 || r.status == 400, "{headers:?} -> {}", r.status);
        assert!(!r.body.contains("\"token\""), "{headers:?} got a token");
    }
    assert_eq!(grant(&svc, "00000000000000000000000000000000").status, 403, "a wrong ticket");
    assert_eq!(grant(&svc, "").status, 403);

    // None of that used up the real ticket.
    let r = grant(&svc, &ticket);
    assert_eq!(r.status, 200, "{}", r.body);
    let token = between(&r.body, "\"token\":\"");
    assert_eq!(token.len(), 32);
    assert_ne!(token, svc.token, "the app gets its own token, never the page's");
    assert!(!r.head.contains("access-control-"), "the grant answer is for the window only");

    let again = grant(&svc, &ticket);
    assert_eq!(again.status, 429, "a second grant straight away: {}", again.body);
    thread::sleep(Duration::from_millis(2100));
    assert_eq!(grant(&svc, &ticket).status, 403, "a ticket works once");
    svc.assert_healthy("tickets");
}

#[test]
fn the_paired_page_can_use_the_controls_and_nothing_else() {
    let mut svc = paired_service();
    let token = pair(&svc);

    for path in ["/api/controls", "/api/state", "/api/battery"] {
        let r = app(&svc, "GET", path, &token, "");
        assert_eq!(r.status, 200, "{path}: {}", r.body);
        assert!(grants_the_app(&r), "{path}: the page could not read the answer");
        assert!(r.head.contains("vary: origin") && r.head.contains("cross-origin-resource-policy: cross-origin"), "{}", r.head);
    }
    let set = app(&svc, "POST", "/api/set", &token, "{\"id\":\"spatial\",\"value\":true}");
    assert!(set.status == 200 && set.body.contains("switched off") && grants_the_app(&set), "{} {}", set.status, set.body);
    let throttled = app(&svc, "POST", "/api/set", &token, "{\"id\":\"spatial\",\"value\":false}");
    assert!(throttled.status == 429 && throttled.body.contains("retry_after_ms") && grants_the_app(&throttled), "{}", throttled.body);

    // The built-in page holds Canal's own token, and granting a pairing is its business alone.
    for (method, path) in [("GET", "/"), ("POST", "/pair/grant"), ("GET", "/nope")] {
        let r = app(&svc, method, path, &token, "{}");
        assert_eq!(r.status, 403, "{method} {path}");
        assert!(!r.body.contains(&svc.token), "{method} {path} leaked the page token");
    }

    // The two tokens are not interchangeable.
    let own = format!("http://127.0.0.1:{}", svc.port);
    let page_token = svc.token.clone();
    assert_eq!(app(&svc, "GET", "/api/battery", &page_token, "").status, 401, "page token from the app");
    assert_eq!(svc.req("GET", "/api/battery", &[("X-Bridge-Token", &token)], b"").status, 401, "app token without an Origin");
    assert_eq!(svc.req("GET", "/api/battery", &[("Origin", &own), ("X-Bridge-Token", &token)], b"").status, 401, "app token from Canal's origin");
    assert_eq!(app(&svc, "GET", "/api/battery", "", "").status, 401);

    // Look-alike origins get nothing, even holding the right token.
    for origin in ["https://evil.example", "https://app.example.evil.com", "https://evilapp.example", "https://APP.example", "https://app.example:8443", "http://app.example", "https://app.example/", "null"] {
        let r = from_origin(&svc, origin, "GET", "/api/battery", &token, "");
        assert_eq!(r.status, 403, "{origin}");
        assert!(!r.head.contains("access-control-"), "{origin} was granted access");
    }
    // The right origin with fetch metadata a real cross-site request cannot have.
    for site in ["same-origin", "none", ""] {
        let mut headers = vec![("Origin", APP), ("X-Bridge-Token", token.as_str())];
        if !site.is_empty() {
            headers.push(("Sec-Fetch-Site", site));
        }
        assert_eq!(svc.req("GET", "/api/battery", &headers, b"").status, 403, "Sec-Fetch-Site {site:?}");
    }
    assert!(svc.running());
    svc.assert_healthy("app permissions");
}

#[test]
fn a_bad_profile_is_refused_whole_and_never_reaches_the_engine() {
    let mut svc = Service::start();
    let huge = format!("{{\"values\":{{{}}}}}", vec!["\"spatial\":true"; 400].join(","));
    assert_eq!(svc.post_json("/api/apply", &huge).status, 413, "over the body limit");

    let many = format!("{{\"values\":{{{}}}}}", vec!["\"spatial\":true"; 200].join(","));
    for body in [
        many.as_str(), "", "nonsense", "[]", "{}", "{\"values\":null}", "{\"values\":[]}", "{\"values\":{}}", "{\"id\":\"spatial\",\"value\":true}",
        "{\"values\":{\"nope\":1}}", "{\"values\":{\"volume\":100}}", "{\"values\":{\"mic_mute\":false}}", "{\"values\":{\"sidetone\":50}}",
        "{\"values\":{\"spatial\":\"yes\"}}", "{\"values\":{\"bass_boost_level\":1e9}}", "{\"values\":{\"eq\":[1,2,3]}}",
        "{\"values\":{\"preset\":\"../../x\"}}", "{\"values\":{\"spatial\":true,\"bass_boost\":true,\"volume\":0}}",
    ] {
        let r = svc.post_json("/api/apply", body);
        assert!(r.body.contains("\"ok\":false"), "{body}: {}", r.body);
        assert!(!r.body.contains("switched off"), "{body} reached the engine: {}", r.body);
    }

    // None of that used anything up: a good profile gets as far as the engine, once.
    let good = "{\"values\":{\"spatial\":true,\"preset\":\"Music\"}}";
    let r = svc.post_json("/api/apply", good);
    assert!(r.status == 200 && r.body.contains("switched off"), "{} {}", r.status, r.body);
    let again = svc.post_json("/api/apply", good);
    assert!(again.status == 429 && again.body.contains("retry_after_ms"), "{} {}", again.status, again.body);
    svc.assert_healthy("bad profiles");
}

#[test]
fn the_paired_page_can_apply_a_profile_and_controls_say_which_it_holds() {
    let mut svc = paired_service();
    let token = pair(&svc);
    let r = app(&svc, "POST", "/api/apply", &token, "{\"values\":{\"spatial\":true}}");
    assert!(r.status == 200 && r.body.contains("switched off") && grants_the_app(&r), "{} {}", r.status, r.body);
    assert_eq!(app(&svc, "GET", "/api/apply", &token, "").status, 405);
    assert_eq!(from_origin(&svc, "https://evil.example", "POST", "/api/apply", &token, "{\"values\":{}}").status, 403);
    let text = svc.req("POST", "/api/apply", &[("X-Bridge-Token", &svc.token), ("Content-Type", "text/plain")], b"{\"values\":{\"spatial\":true}}");
    assert_eq!(text.status, 400, "{}", text.body);

    let controls = app(&svc, "GET", "/api/controls", &token, "").body;
    assert_eq!(controls.matches("\"profile\":true").count(), 21, "{controls}");
    svc.assert_healthy("profiles from the app");
}

#[test]
fn the_version_is_told_to_token_holders_and_nobody_else() {
    let mut svc = paired_service();
    let token = pair(&svc);
    let field = format!("\"version\":\"{}\"", env!("CARGO_PKG_VERSION"));

    let r = app(&svc, "GET", "/api/state", &token, "");
    assert!(r.status == 200 && r.body.contains(&field), "{} {}", r.status, r.body);
    let own = svc.req("GET", "/api/state", &[("X-Bridge-Token", &svc.token)], b"");
    assert!(own.body.contains(&field), "{}", own.body);

    let refused = [
        app(&svc, "GET", "/api/state", "", ""),
        app(&svc, "GET", "/api/state", &"0".repeat(32), ""),
        from_origin(&svc, "https://evil.example", "GET", "/api/state", &token, ""),
        svc.get("/api/state"),
        svc.get("/"),
        open_window(&svc),
        svc.req("OPTIONS", "/api/state", &[("Origin", APP), ("Access-Control-Request-Method", "GET")], b""),
    ];
    for r in refused {
        assert!(!r.body.contains(&field), "{} {}", r.status, r.body);
    }
    svc.assert_healthy("asking for the version");
}

#[test]
fn what_canal_says_about_this_computer_is_version_numbers_and_nothing_else() {
    let mut svc = paired_service();
    let token = pair(&svc);
    let r = app(&svc, "GET", "/api/state", &token, "");
    assert_eq!(r.status, 200, "{}", r.body);

    // Windows is always there, as three plain numbers.
    let windows = r.body.split("\"windows\":\"").nth(1).and_then(|t| t.split('"').next()).unwrap_or("");
    let numbers: Vec<&str> = windows.split('.').collect();
    assert!(numbers.len() == 3 && numbers.iter().all(|n| !n.is_empty() && n.len() <= 9 && n.bytes().all(|b| b.is_ascii_digit())), "{windows:?}");
    // No device was opened, so there is no Razer library to name.
    assert!(!r.body.contains("\"razer\""), "{}", r.body);

    // Nothing that identifies the person, the folders or this pairing leaves with it.
    for secret in [std::env::var("USERNAME").unwrap_or_default(), std::env::var("USERPROFILE").unwrap_or_default(), std::env::var("COMPUTERNAME").unwrap_or_default(), token.clone(), svc.token.clone(), "\\\\".to_string(), "C:".to_string()] {
        assert!(secret.is_empty() || !r.body.to_lowercase().contains(&secret.to_lowercase()), "the reply holds {secret:?}: {}", r.body);
    }

    // Asking in odd ways adds nothing: a query string, a body and spoofed values change no field.
    for path in ["/api/state?razer=C:%5CUsers%5Cx", "/api/state?windows=1.2.3"] {
        let q = app(&svc, "GET", path, &token, "");
        assert!(q.body.contains(&format!("\"windows\":\"{windows}\"")) && !q.body.contains("Users") && !q.body.contains("\"razer\""), "{}", q.body);
    }
    let posted = app(&svc, "POST", "/api/state", &token, "{\"razer\":\"1.0\",\"windows\":\"0.0.0\"}");
    assert!(!posted.body.contains("\"razer\"") && !posted.body.contains("0.0.0"), "{} {}", posted.status, posted.body);
    svc.assert_healthy("asking about this computer");
}

#[test]
fn preflight_is_answered_only_for_the_paired_page_and_its_routes() {
    let mut svc = paired_service();
    let ask = |origin: &str, path: &str, method: &str, extra: &[(&str, &str)]| {
        let mut headers = vec![("Origin", origin), ("Sec-Fetch-Site", "cross-site"), ("Sec-Fetch-Mode", "cors"), ("Access-Control-Request-Method", method)];
        headers.extend_from_slice(extra);
        svc.req("OPTIONS", path, &headers, b"")
    };
    let wanted = [("Access-Control-Request-Headers", "content-type,x-bridge-token")];
    for (path, method) in [("/api/controls", "GET"), ("/api/state", "GET"), ("/api/battery", "GET"), ("/api/set", "POST"), ("/api/eq_reset", "POST"), ("/api/apply", "POST"), ("/api/unpair", "POST"), ("/api/quit", "POST")] {
        let r = ask(APP, path, method, &wanted);
        assert_eq!(r.status, 204, "{method} {path}");
        assert!(grants_the_app(&r), "{path}");
        assert!(r.head.contains("access-control-allow-methods: get, post") && r.head.contains("access-control-allow-headers: x-bridge-token, content-type"), "{}", r.head);
        assert!(!r.head.contains("access-control-allow-private-network"), "only when asked");
        assert!(!r.head.contains("access-control-allow-credentials"), "no cookies, ever");
    }
    let private = ask(APP, "/api/set", "POST", &[("Access-Control-Request-Private-Network", "true")]);
    assert!(private.head.contains("access-control-allow-private-network: true"), "{}", private.head);

    let refused = [
        ask(APP, "/api/quit", "GET", &wanted),
        ask(APP, "/pair/grant", "POST", &wanted),
        ask(APP, "/", "GET", &[]),
        ask(APP, "/api/set", "DELETE", &wanted),
        ask(APP, "/api/set", "GET", &wanted),
        ask(APP, "/api/battery", "POST", &wanted),
        ask(APP, "/api/set", "POST", &[("Access-Control-Request-Headers", "content-type,authorization")]),
        ask("https://evil.example", "/api/set", "POST", &wanted),
    ];
    for r in &refused {
        assert_eq!(r.status, 403, "{}", r.head);
        assert!(!r.head.contains("access-control-"), "a refused preflight granted something: {}", r.head);
    }
    svc.assert_healthy("preflights");
}

#[test]
fn the_paired_page_can_stop_canal_and_nobody_else_can() {
    let mut svc = paired_service();
    let token = pair(&svc);
    assert_eq!(app(&svc, "POST", "/api/quit", "", "{}").status, 401, "no token");
    assert_eq!(app(&svc, "POST", "/api/quit", &"0".repeat(32), "{}").status, 401, "wrong token");
    assert_eq!(from_origin(&svc, "https://evil.example", "POST", "/api/quit", &token, "{}").status, 403);
    assert!(svc.running(), "a refused request stopped Canal");

    let r = app(&svc, "POST", "/api/quit", &token, "{}");
    assert!(r.status == 200 && grants_the_app(&r), "{} {}", r.status, r.body);
    let deadline = Instant::now() + Duration::from_secs(5);
    while svc.child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "service did not stop");
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn nothing_after_link_is_read_as_an_option() {
    // What a hostile `canal:` link could try to smuggle in if it broke out of its quotes.
    let mut svc = Service::start_with(&["--link", "canal:start", "--allow-origin", "https://evil.example", "--port", "1", "--no-such-option"]);
    assert!(svc.running());
    assert_eq!(svc.req("GET", "/pair?origin=https%3A%2F%2Fevil.example", &NAVIGATION, b"").status, 404, "pairing was switched on");
    svc.assert_healthy("a link with options in it");

    // What comes before it still counts.
    let mut svc = Service::start_with(&["--allow-origin", APP, "--link", "canal:start"]);
    pair(&svc);
    svc.assert_healthy("started from a link");
}

#[test]
fn pairing_again_or_unpairing_ends_the_old_token() {
    let mut svc = paired_service();
    let first = pair(&svc);
    assert_eq!(app(&svc, "GET", "/api/battery", &first, "").status, 200);
    thread::sleep(Duration::from_millis(2100));
    let second = pair(&svc);
    assert_ne!(first, second);
    assert_eq!(app(&svc, "GET", "/api/battery", &first, "").status, 401, "the old pairing is over");
    assert_eq!(app(&svc, "GET", "/api/battery", &second, "").status, 200);

    // A stranger cannot unpair the app.
    assert_eq!(from_origin(&svc, "https://evil.example", "POST", "/api/unpair", &second, "{}").status, 403);
    assert_eq!(app(&svc, "POST", "/api/unpair", "wrong", "{}").status, 401);
    assert_eq!(app(&svc, "GET", "/api/battery", &second, "").status, 200);

    let r = app(&svc, "POST", "/api/unpair", &second, "{}");
    assert!(r.status == 200 && r.body.contains("\"ok\":true"), "{}", r.body);
    assert_eq!(app(&svc, "GET", "/api/battery", &second, "").status, 401);
    let tok = svc.token.clone();
    assert_eq!(svc.req("GET", "/api/battery", &[("X-Bridge-Token", &tok)], b"").status, 200, "Canal's own page is unaffected");
    svc.assert_healthy("revocation");
}
