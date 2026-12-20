//! What Canal says about the machine it runs on, for the web app's "Copy details". Only version
//! numbers: nothing that names a person, a folder or a device.

/// Longest version text that is passed on ("10.0.26300" is 10).
const MAX: usize = 24;

/// A version number as text, or nothing. Only digits and single dots between them are let through
/// (`1.1.42.1`), so whatever a library or the system returns, no name, path or key can leave in
/// its place.
pub fn plain_version(raw: &str) -> Option<String> {
    let ok = !raw.is_empty() && raw.len() <= MAX && raw.split('.').all(|part| !part.is_empty() && part.len() <= 9 && part.bytes().all(|b| b.is_ascii_digit()));
    ok.then(|| raw.to_string())
}

#[repr(C)]
struct OsVersion {
    size: u32,
    major: u32,
    minor: u32,
    build: u32,
    platform: u32,
    csd: [u16; 128],
}

#[link(name = "ntdll")]
extern "system" {
    fn RtlGetVersion(info: *mut OsVersion) -> i32;
}

/// The Windows version as `10.0.26300`. `RtlGetVersion` tells the truth, unlike the older calls
/// that report what an application's manifest claims.
pub fn windows_version() -> Option<String> {
    let mut v = OsVersion { size: std::mem::size_of::<OsVersion>() as u32, major: 0, minor: 0, build: 0, platform: 0, csd: [0; 128] };
    // SAFETY: the struct is laid out and sized as the API defines, and lives for the call.
    let status = unsafe { RtlGetVersion(&mut v) };
    if status != 0 {
        return None;
    }
    plain_version(&format!("{}.{}.{}", v.major, v.minor, v.build))
}

/// The two fields appended to `GET /api/state`, each only if it is known and plain.
pub fn state_fields(razer: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(v) = razer.and_then(plain_version) {
        out.push_str(&format!(",\"razer\":\"{v}\""));
    }
    if let Some(v) = windows_version() {
        out.push_str(&format!(",\"windows\":\"{v}\""));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_versions_pass() {
        for v in ["1", "1.1.42.1", "10.0.26300", "0.10.0"] {
            assert_eq!(plain_version(v).as_deref(), Some(v));
        }
    }

    #[test]
    fn anything_else_is_dropped() {
        let long = "1.".repeat(20) + "1";
        let odd = [
            "",
            ".",
            "1.",
            ".1",
            "1..2",
            "1.2.3 ",
            " 1.2",
            "1.2\n",
            "v1.2.3",
            "1.2.3-beta",
            "1.2.3\"}",
            "1.2,\"x\":1",
            r"C:\Users\someone\Razer",
            "someone",
            "٣.٤",
            "1234567890.1",
            &long,
        ];
        for v in odd {
            assert_eq!(plain_version(v), None, "{v:?}");
        }
    }

    #[test]
    fn the_windows_version_is_numbers_only() {
        let v = windows_version().expect("RtlGetVersion works");
        assert_eq!(plain_version(&v).as_deref(), Some(v.as_str()));
        assert_eq!(v.split('.').count(), 3, "{v}");
    }

    #[test]
    fn a_hostile_library_version_never_reaches_the_reply() {
        for bad in ["1.0\",\"token\":\"x", r"C:\Users\someone\x.dll", "1.0.0\n"] {
            let fields = state_fields(Some(bad));
            assert!(!fields.contains("razer"), "{fields}");
            assert!(!fields.contains("someone") && !fields.contains('\\') && !fields.contains("token"), "{fields}");
        }
        assert!(state_fields(Some("1.1.42.1")).contains(",\"razer\":\"1.1.42.1\""));
        assert!(!state_fields(None).contains("razer"));
    }
}
