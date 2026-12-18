//! Minimal JSON reader/writer helpers. The bridge only needs to read small objects (requests and
//! the THX DLL's replies) and write small objects, so this avoids pulling in serde.

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn parse(s: &str) -> Result<Json, String> {
        let mut p = Parser { b: s.as_bytes(), i: 0 };
        p.ws();
        let v = p.value(0)?;
        p.ws();
        if p.i != p.b.len() {
            return Err("trailing characters after JSON value".into());
        }
        Ok(v)
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
}

/// JSON string literal (with quotes) for `s`.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A float as JSON (finite numbers only; anything else becomes null).
pub fn num(n: f64) -> String {
    if n.is_finite() {
        if n == n.trunc() && n.abs() < 1e15 {
            format!("{}", n as i64)
        } else {
            format!("{n}")
        }
    } else {
        "null".into()
    }
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> Result<(), String> {
        if self.b.get(self.i) == Some(&c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected '{}' at byte {}", c as char, self.i))
        }
    }

    fn lit(&mut self, word: &str, v: Json) -> Result<Json, String> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(v)
        } else {
            Err(format!("bad literal at byte {}", self.i))
        }
    }

    fn value(&mut self, depth: u32) -> Result<Json, String> {
        if depth > 32 {
            return Err("JSON nested too deeply".into());
        }
        match self.b.get(self.i) {
            Some(b'{') => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Json::Obj(items));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.ws();
                    self.eat(b':')?;
                    self.ws();
                    items.push((k, self.value(depth + 1)?));
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Json::Obj(items));
                        }
                        _ => return Err(format!("expected ',' or '}}' at byte {}", self.i)),
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Json::Arr(items));
                }
                loop {
                    self.ws();
                    items.push(self.value(depth + 1)?);
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Json::Arr(items));
                        }
                        _ => return Err(format!("expected ',' or ']' at byte {}", self.i)),
                    }
                }
            }
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.lit("true", Json::Bool(true)),
            Some(b'f') => self.lit("false", Json::Bool(false)),
            Some(b'n') => self.lit("null", Json::Null),
            Some(c) if *c == b'-' || c.is_ascii_digit() => {
                let start = self.i;
                while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[start..self.i])
                    .ok()
                    .and_then(|t| t.parse::<f64>().ok())
                    .map(Json::Num)
                    .ok_or_else(|| format!("bad number at byte {start}"))
            }
            _ => Err(format!("unexpected input at byte {}", self.i)),
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let h = self.b.get(self.i..self.i + 4).ok_or("short \\u escape")?;
        let s = std::str::from_utf8(h).map_err(|_| "bad \\u escape")?;
        self.i += 4;
        u32::from_str_radix(s, 16).map_err(|_| "bad \\u escape".to_string())
    }

    fn string(&mut self) -> Result<String, String> {
        self.eat(b'"')?;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = *self.b.get(self.i).ok_or("unterminated string")?;
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = *self.b.get(self.i).ok_or("unterminated escape")?;
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let mut cp = self.hex4()?;
                            if (0xD800..0xDC00).contains(&cp) && self.b[self.i..].starts_with(b"\\u") {
                                self.i += 2;
                                let lo = self.hex4()?;
                                cp = 0x10000 + ((cp - 0xD800) << 10) + (lo.wrapping_sub(0xDC00) & 0x3FF);
                            }
                            char::from_u32(cp).unwrap_or('\u{FFFD}')
                        }
                        _ => return Err("bad escape".into()),
                    };
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                c => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|_| "invalid UTF-8 in string".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Small deterministic generator, so a failure can be reproduced from its seed.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    #[test]
    fn reads_the_requests_the_api_expects() {
        let j = Json::parse(r#" {"id":"volume","value":42.5,"on":true,"x":null,"list":[1,2,3]} "#).unwrap();
        assert_eq!(j.get("id").and_then(Json::as_str), Some("volume"));
        assert_eq!(j.get("value").and_then(Json::as_f64), Some(42.5));
        assert_eq!(j.get("on").and_then(Json::as_bool), Some(true));
        assert_eq!(j.get("list").and_then(Json::as_array).map(|a| a.len()), Some(3));
        assert_eq!(j.get("missing"), None);
    }

    #[test]
    fn reads_escapes_and_unicode() {
        let j = Json::parse(r#""a\"b\\c\n\u00e9\u20ac\ud83d\ude00""#).unwrap();
        assert_eq!(j.as_str(), Some("a\"b\\c\n\u{e9}\u{20ac}\u{1f600}"));
    }

    #[test]
    fn rejects_malformed_input_without_panicking() {
        for bad in [
            "", " ", "{", "}", "[", "]", "{\"a\"}", "{\"a\":}", "{\"a\":1,}", "[1,]", "[1 2]", "tru", "nul", "01x",
            "\"abc", "\"\\x\"", "\"\\u12\"", "\"\\ud800\"", "\"\\ud800\\u0041\"", "1 2", "{} {}", "'a'", "NaN", "Infinity", "-", "1e", "\u{0}",
            "{\"a\":1}x", "[[[[", "\"\u{1}\"",
        ] {
            // Some of these may be accepted by a lenient reader; the requirement is "never panic".
            let _ = Json::parse(bad);
        }
        for bad in ["", "{", "[1,]", "{\"a\":1,}", "tru", "{} {}", "NaN", "{\"a\"}", "\"abc"] {
            assert!(Json::parse(bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn very_deep_nesting_is_refused_not_crashed() {
        // The reader allows 33 levels (depth counts from zero); anything deeper is an error.
        for depth in [34usize, 100, 10_000, 200_000] {
            let open = "[".repeat(depth);
            let close = "]".repeat(depth);
            assert!(Json::parse(&format!("{open}{close}")).is_err(), "depth {depth}");
            let objs = "{\"a\":".repeat(depth) + "1" + &"}".repeat(depth);
            assert!(Json::parse(&objs).is_err(), "object depth {depth}");
        }
        let ok = "[".repeat(30) + &"]".repeat(30);
        assert!(Json::parse(&ok).is_ok());
    }

    #[test]
    fn huge_and_odd_numbers_do_not_panic() {
        for n in ["1e999", "-1e999", "1e-999", "123456789012345678901234567890", "0.0000000000000000000001", "-0", "1E+2", "00", "1.", ".5"] {
            let _ = Json::parse(n);
        }
        if let Ok(j) = Json::parse("1e999") {
            // Whatever the reader does, the value must not be passed on as a usable number.
            assert!(j.as_f64().map_or(true, |v| !v.is_finite() || v > 1e300));
        }
    }

    #[test]
    fn quoted_text_always_reads_back_the_same() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let alphabet: Vec<char> = "ab \"\\/\n\r\t\u{0}\u{1f}\u{7f}\u{e9}\u{20ac}\u{1f600}".chars().collect();
        for _ in 0..20_000 {
            let len = rng.below(24);
            let s: String = (0..len).map(|_| alphabet[rng.below(alphabet.len())]).collect();
            let back = Json::parse(&quote(&s)).unwrap_or_else(|e| panic!("quote({s:?}) did not parse: {e}"));
            assert_eq!(back.as_str(), Some(s.as_str()));
        }
    }

    #[test]
    fn numbers_are_written_plainly() {
        assert_eq!(num(5.0), "5");
        assert_eq!(num(-0.5), "-0.5");
        assert_eq!(num(f64::NAN), "null");
        assert_eq!(num(f64::INFINITY), "null");
        assert_eq!(num(1e20), "100000000000000000000");
    }

    /// Feeds the parser random bytes and damaged copies of valid documents. The service aborts on
    /// any panic, so "returns, one way or the other" is the whole requirement.
    #[test]
    fn fuzzing_never_panics() {
        let seeds: [&str; 6] = [
            r#"{"id":"volume","value":42}"#,
            r#"{"id":"eq","value":[1,2,3,4,5,6,7,8,9,10]}"#,
            r#"{"id":"preset","value":"Game Mode"}"#,
            r#"{"eq":[0.0,-3.5,4.0],"result":true,"name":"x\u00e9\n"}"#,
            r#"[true,false,null,1e5,-2.5E-3,"\ud83d\ude00",{"a":{"b":[]}}]"#,
            r#"{"count":4,"list":["Broadcast","Conference","Flat","MicBoost"]}"#,
        ];
        let mut rng = Rng(0xDEAD_BEEF_CAFE_F00D);
        for i in 0..300_000u32 {
            let bytes: Vec<u8> = if i % 3 == 0 {
                (0..rng.below(64)).map(|_| rng.next() as u8).collect()
            } else {
                let mut b = seeds[rng.below(seeds.len())].as_bytes().to_vec();
                for _ in 0..1 + rng.below(4) {
                    if b.is_empty() {
                        break;
                    }
                    let at = rng.below(b.len());
                    match rng.below(3) {
                        0 => b[at] = rng.next() as u8,
                        1 => {
                            b.remove(at);
                        }
                        _ => b.insert(at, b"{}[]\":,\\0-.eE tfn"[rng.below(17)]),
                    }
                }
                b
            };
            let text = String::from_utf8_lossy(&bytes);
            let _ = Json::parse(&text);
        }
    }
}
