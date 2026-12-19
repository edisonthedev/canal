//! Pairing: how the one allowed web page is given permission to use the bridge.
//!
//! Nothing here is reachable unless Canal was started with `--allow-origin <origin>`. Then:
//!
//!  1. The page opens `/pair` in a small window served by Canal. The window gets a single-use
//!     ticket that is good for 60 seconds.
//!  2. The window asks the page that opened it to prove its origin (a `postMessage` the browser
//!     delivers only to that exact origin). Only after the right origin answers does it offer
//!     "Allow".
//!  3. On Allow, the window trades the ticket for a fresh app token and posts it to the opener,
//!     again addressed to that exact origin, so a different page that opened the window gets
//!     nothing.
//!
//! The app token only works for requests that carry the allowed origin, only on the control
//! routes, and is replaced by the next grant (so pairing again revokes the old one). It lives in
//! memory only and ends with the process.

use std::time::{Duration, Instant};

const TICKET_LIFETIME: Duration = Duration::from_secs(60);
/// A grant needs a person to click, so two within this gap are not a person.
const MIN_GRANT_GAP: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// No open ticket, or not the one that was offered.
    BadTicket,
    /// The ticket was offered too long ago.
    Expired,
    /// Another grant happened a moment ago; try again after this many milliseconds.
    TooSoon(u64),
}

pub struct Pairing {
    origin: Option<String>,
    ticket: Option<(String, Instant)>,
    token: Option<String>,
    last_grant: Option<Instant>,
}

impl Pairing {
    pub fn new(origin: Option<String>) -> Pairing {
        Pairing { origin, ticket: None, token: None, last_grant: None }
    }

    /// The one origin allowed to pair, or none when pairing is switched off.
    pub fn origin(&self) -> Option<&str> {
        self.origin.as_deref()
    }

    /// Opens a ticket for the pairing window. A new one replaces any earlier one.
    pub fn offer(&mut self, ticket: String, now: Instant) {
        self.ticket = Some((ticket, now));
    }

    /// Trades a ticket for the app token `new_token`, replacing any earlier token. A ticket works
    /// once. A wrong ticket changes nothing, so a guess cannot use up the real one.
    pub fn grant(&mut self, presented: &str, new_token: String, now: Instant) -> Result<(), Refusal> {
        if let Some(last) = self.last_grant {
            let since = now.saturating_duration_since(last);
            if since < MIN_GRANT_GAP {
                return Err(Refusal::TooSoon((MIN_GRANT_GAP - since).as_millis() as u64 + 1));
            }
        }
        let Some((ticket, offered)) = &self.ticket else { return Err(Refusal::BadTicket) };
        if now.saturating_duration_since(*offered) > TICKET_LIFETIME {
            self.ticket = None;
            return Err(Refusal::Expired);
        }
        if !ct_eq(ticket.as_bytes(), presented.as_bytes()) {
            return Err(Refusal::BadTicket);
        }
        self.ticket = None;
        self.token = Some(new_token);
        self.last_grant = Some(now);
        Ok(())
    }

    /// True if `presented` is the current app token.
    pub fn accepts(&self, presented: &str) -> bool {
        self.token.as_deref().map_or(false, |t| ct_eq(t.as_bytes(), presented.as_bytes()))
    }

    /// Ends the pairing: the app token stops working.
    pub fn revoke(&mut self) {
        self.token = None;
    }
}

/// Compares two byte strings without stopping at the first difference.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Checks the value of `--allow-origin` and returns it unchanged if it is acceptable.
///
/// Accepted: `https://host[:port]` for a real host name, and `http://localhost[:port]` or
/// `http://127.0.0.1[:port]` for development. Everything else is refused: other schemes, paths,
/// wildcards, user names, upper case, IP addresses (apart from the loopback one), and explicit
/// default ports (browsers never send them, so such an origin could never match).
pub fn parse_origin(s: &str) -> Result<String, String> {
    let bad = |why: &str| Err(format!("not an acceptable origin ({why})"));
    if s.is_empty() || s.len() > 100 {
        return bad("length");
    }
    let Some((scheme, rest)) = s.split_once("://") else { return bad("no scheme") };
    let (host, port) = match rest.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (rest, None),
    };
    if let Some(p) = port {
        let n = match p.parse::<u16>() {
            Ok(n) if n >= 1 && p == n.to_string() => n,
            _ => return bad("port"),
        };
        if (scheme == "https" && n == 443) || (scheme == "http" && n == 80) {
            return bad("default port");
        }
    }
    let name_ok = !host.is_empty()
        && host.len() <= 253
        && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
        && host.split('.').all(|l| !l.is_empty() && !l.starts_with('-') && !l.ends_with('-'));
    if !name_ok {
        return bad("host");
    }
    match scheme {
        "https" => {
            // A real host name ends in a label that starts with a letter (a top-level domain);
            // anything number-like at the end is an address in disguise.
            let tld_ok = host.rsplit('.').next().and_then(|l| l.bytes().next()).map_or(false, |b| b.is_ascii_lowercase());
            if !tld_ok || (!host.contains('.') && host != "localhost") {
                return bad("host");
            }
        }
        "http" => {
            if host != "localhost" && host != "127.0.0.1" {
                return bad("http is only for localhost");
            }
        }
        _ => return bad("scheme"),
    }
    Ok(s.to_string())
}

/// Decodes `%XX` escapes (and nothing else: `+` stays a plus). Refuses broken escapes and results
/// that are not valid UTF-8.
pub fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            if !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64, base: Instant) -> Instant {
        base + Duration::from_secs(secs)
    }

    #[test]
    fn a_ticket_buys_one_token_once() {
        let t0 = Instant::now();
        let mut p = Pairing::new(Some("https://app.example".into()));
        assert!(!p.accepts(""), "nothing is paired yet");
        p.offer("ticket".into(), t0);
        assert_eq!(p.grant("ticket", "tok1".into(), at(1, t0)), Ok(()));
        assert!(p.accepts("tok1"));
        assert!(!p.accepts("tok2") && !p.accepts("") && !p.accepts("tok"), "only the exact token");
        assert_eq!(p.grant("ticket", "tok2".into(), at(10, t0)), Err(Refusal::BadTicket), "a ticket works once");
        assert!(p.accepts("tok1") && !p.accepts("tok2"));
    }

    #[test]
    fn a_wrong_ticket_changes_nothing() {
        let t0 = Instant::now();
        let mut p = Pairing::new(Some("https://app.example".into()));
        assert_eq!(p.grant("anything", "t".into(), t0), Err(Refusal::BadTicket), "no ticket was ever offered");
        p.offer("right".into(), t0);
        for guess in ["", "wrong", "righ", "right ", "RIGHT"] {
            assert_eq!(p.grant(guess, "t".into(), at(1, t0)), Err(Refusal::BadTicket), "{guess:?}");
        }
        assert_eq!(p.grant("right", "t".into(), at(2, t0)), Ok(()), "guesses did not use up the real ticket");
    }

    #[test]
    fn a_ticket_expires() {
        let t0 = Instant::now();
        let mut p = Pairing::new(Some("https://app.example".into()));
        p.offer("t".into(), t0);
        assert_eq!(p.grant("t", "tok".into(), at(61, t0)), Err(Refusal::Expired));
        assert_eq!(p.grant("t", "tok".into(), at(62, t0)), Err(Refusal::BadTicket), "an expired ticket is gone");
        p.offer("t2".into(), at(100, t0));
        assert_eq!(p.grant("t2", "tok".into(), at(159, t0)), Ok(()), "just inside the minute");
    }

    #[test]
    fn a_new_ticket_replaces_the_old_one() {
        let t0 = Instant::now();
        let mut p = Pairing::new(Some("https://app.example".into()));
        p.offer("first".into(), t0);
        p.offer("second".into(), at(1, t0));
        assert_eq!(p.grant("first", "t".into(), at(2, t0)), Err(Refusal::BadTicket));
        assert_eq!(p.grant("second", "t".into(), at(2, t0)), Ok(()));
    }

    #[test]
    fn pairing_again_revokes_the_old_token_and_grants_are_spaced() {
        let t0 = Instant::now();
        let mut p = Pairing::new(Some("https://app.example".into()));
        p.offer("a".into(), t0);
        p.grant("a", "old".into(), t0).unwrap();
        p.offer("b".into(), at(1, t0));
        match p.grant("b", "new".into(), at(1, t0)) {
            Err(Refusal::TooSoon(ms)) => assert!((1..=2001).contains(&ms), "{ms}"),
            other => panic!("expected a wait, got {other:?}"),
        }
        assert!(p.accepts("old"), "a refused grant changes nothing");
        assert_eq!(p.grant("b", "new".into(), at(3, t0)), Ok(()));
        assert!(!p.accepts("old") && p.accepts("new"), "the new grant replaced the old token");
    }

    #[test]
    fn revoking_ends_the_pairing() {
        let t0 = Instant::now();
        let mut p = Pairing::new(Some("https://app.example".into()));
        p.offer("a".into(), t0);
        p.grant("a", "tok".into(), t0).unwrap();
        p.revoke();
        assert!(!p.accepts("tok"));
    }

    #[test]
    fn only_well_formed_origins_are_accepted() {
        for ok in [
            "https://edisonthedev.github.io", "https://app.example.com", "https://a.b", "https://example.com:8443", "https://xn--e1afmkfd.xn--p1ai",
            "http://localhost", "http://localhost:5173", "http://127.0.0.1", "http://127.0.0.1:4173", "https://localhost:5173",
        ] {
            assert_eq!(parse_origin(ok).as_deref(), Ok(ok), "{ok}");
        }
        for bad in [
            "", "*", "https://", "https:///", "https://*.example.com", "https://*", "https://example.com/", "https://example.com/x", "https://example.com?x=1", "https://example.com#x",
            "http://example.com", "http://192.168.1.5", "http://localhost.evil.com", "ftp://example.com", "file://x", "example.com", "//example.com", "javascript:alert(1)",
            "HTTPS://example.com", "https://Example.com", "https://EXAMPLE.COM", "https://user@example.com", "https://user:pw@example.com", "https://example.com:",
            "https://example.com:0", "https://example.com:65536", "https://example.com:08080", "https://example.com:80a", "https://example.com:443", "http://localhost:80",
            "https://exa mple.com", "https://example..com", "https://-example.com", "https://example-.com", "https://.example.com", "https://example.com.", "https://1.2.3.4", "https://127.0.0.1x",
            "https://intranet", "https://example.com\n", "https://example.com\0", "https://exämple.com", "null", "https://example.com,https://evil.com", "https://example.com https://evil.com",
        ] {
            assert!(parse_origin(bad).is_err(), "{bad:?} was accepted");
        }
        assert!(parse_origin(&format!("https://{}.com", "a".repeat(120))).is_err(), "overlong");
    }

    #[test]
    fn percent_decoding_is_strict() {
        assert_eq!(percent_decode("https%3A%2F%2Fapp.example").as_deref(), Some("https://app.example"));
        assert_eq!(percent_decode("plain").as_deref(), Some("plain"));
        assert_eq!(percent_decode("a+b").as_deref(), Some("a+b"), "plus is not a space");
        assert_eq!(percent_decode("%7e").as_deref(), Some("~"));
        for bad in ["%", "%4", "%zz", "%4g", "a%", "%%41", "%ff", "%c3%28"] {
            assert_eq!(percent_decode(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn comparing_secrets_looks_at_every_byte() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd") && !ct_eq(b"abc", b"ab") && !ct_eq(b"", b"a"));
        assert!(ct_eq(b"", b""));
    }
}
