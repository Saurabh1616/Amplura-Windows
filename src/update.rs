//! Release checking, SHA-256 verification and privacy-friendly telemetry payloads.
//! Pure Rust with no platform or extra crate dependencies; tested on any system.

use serde::Deserialize;

pub const GITHUB_REPO: &str = "Saurabh1616/Amplura-Windows";
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/Saurabh1616/Amplura-Windows/releases?per_page=15";
pub const RELEASES_PAGE_URL: &str = "https://github.com/Saurabh1616/Amplura-Windows/releases";
pub const CHECKSUMS_ASSET: &str = "SHA256SUMS.txt";

/// Optional build-time telemetry endpoint (e.g. `https://amplura-telemetry.<you>.workers.dev/heartbeat`).
/// Empty unless `AMPLURA_TELEMETRY_URL` is set at compile time.
pub const TELEMETRY_ENDPOINT: Option<&'static str> = match option_env!("AMPLURA_TELEMETRY_URL") {
    Some(s) if !s.is_empty() => Some(s),
    _ => None,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub html_url: String,
    pub notes: String,
    pub prerelease: bool,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub helper_name: String,
    pub helper_url: Option<String>,
    pub checksums_url: Option<String>,
}

/// Asset filenames for the current CPU architecture.
pub fn arch_assets(arch: &str) -> (&'static str, &'static str, &'static str) {
    match arch {
        "aarch64" | "arm64" => ("Amplura-arm64.exe", "amplura-updater-arm64.exe", "arm64"),
        _ => ("Amplura-x64.exe", "amplura-updater-x64.exe", "x64"),
    }
}

/// Parses `v1.2.3` or `1.2.3-beta` into `(1, 2, 3)`.
pub fn parse_version(tag: &str) -> Option<(u64, u64, u64)> {
    let clean = tag.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer(remote_tag: &str, current: &str) -> bool {
    matches!((parse_version(remote_tag), parse_version(current)), (Some(r), Some(c)) if r > c)
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Picks the highest-version non-draft release containing the requested architecture executable.
pub fn pick_latest_release(
    json: &str,
    asset_name: &str,
    helper_name: &str,
    include_prereleases: bool,
) -> Option<ReleaseInfo> {
    let releases: Vec<GhRelease> = serde_json::from_str(json).ok()?;
    releases
        .into_iter()
        .filter(|r| !r.draft && (include_prereleases || !r.prerelease))
        .filter_map(|r| {
            let ver = parse_version(&r.tag_name)?;
            let asset = r
                .assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(asset_name))?;
            if !asset.browser_download_url.starts_with("https://") {
                return None;
            }
            let helper_url = r
                .assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(helper_name))
                .map(|a| a.browser_download_url.clone())
                .filter(|u| u.starts_with("https://"));
            let checksums_url = r
                .assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(CHECKSUMS_ASSET))
                .map(|a| a.browser_download_url.clone())
                .filter(|u| u.starts_with("https://"));
            Some((
                ver,
                ReleaseInfo {
                    version: format!("{}.{}.{}", ver.0, ver.1, ver.2),
                    tag: r.tag_name,
                    html_url: r.html_url,
                    notes: r.body.unwrap_or_default(),
                    prerelease: r.prerelease,
                    asset_name: asset.name.clone(),
                    asset_url: asset.browser_download_url.clone(),
                    asset_size: asset.size,
                    helper_name: helper_name.to_string(),
                    helper_url,
                    checksums_url,
                },
            ))
        })
        .max_by_key(|(ver, _)| *ver)
        .map(|(_, info)| info)
}

/// Parses standard `sha256sum` output (`<hex>  <filename>` or `<hex> *<filename>`).
pub fn parse_sha256sum(text: &str, filename: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((hash, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let hash = hash.trim();
        let name = rest.trim().trim_start_matches('*');
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && (name.eq_ignore_ascii_case(filename) || base.eq_ignore_ascii_case(filename))
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Splits an `https://` URL into `(host, port, path_and_query)`. Refuses non-HTTPS URLs.
pub fn parse_https_url(url: &str) -> Option<(&str, u16, &str)> {
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains([' ', '\r', '\n']) {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() => (h, p.parse::<u16>().ok()?),
        _ => (authority, 443),
    };
    if host.is_empty() || path.contains(['\r', '\n']) {
        return None;
    }
    Some((host, port, path))
}

/// Formats 16 random bytes as a canonical lowercase RFC 4122 UUID v4 string.
pub fn format_uuid_v4(mut bytes: [u8; 16]) -> String {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// Builds the strictly minimal, anonymous telemetry payload.
pub fn build_telemetry_payload(install_id: &str, version: &str, arch: &str, os: &str) -> String {
    serde_json::json!({
        "install_id": install_id,
        "version": version,
        "arch": arch,
        "os": os,
    })
    .to_string()
}

/// Constant-time-style comparison between the SHA-256 digest of `bytes` and `expected_hex`.
pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> bool {
    let expected = expected_hex.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let actual = sha256_hex(bytes);
    let mut diff = 0u8;
    for (a, b) in actual.bytes().zip(expected.bytes()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Pure-Rust FIPS 180-4 SHA-256 digest, returned as 64 lowercase hex characters.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9 + 63) & !63);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in padded.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    h.iter().map(|word| format!("{word:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert!(verify_sha256(
            b"abc",
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        ));
        assert!(!verify_sha256(b"abd", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    }

    #[test]
    fn versions_compare_correctly() {
        assert_eq!(parse_version("v0.1.2"), Some((0, 1, 2)));
        assert_eq!(parse_version("1.10.0-beta.1"), Some((1, 10, 0)));
        assert_eq!(parse_version("not-a-version"), None);
        assert!(is_newer("v0.1.3", "0.1.2"));
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(!is_newer("v0.1.2", "0.1.2"));
        assert!(!is_newer("v0.1.1", "0.1.2"));
    }

    #[test]
    fn picks_best_release_and_checksums() {
        let json = r#"[
            {"tag_name":"v0.1.4","draft":true,"prerelease":false,"html_url":"https://github.com/x","assets":[{"name":"Amplura-x64.exe","browser_download_url":"https://github.com/draft.exe","size":10}]},
            {"tag_name":"v0.1.3","draft":false,"prerelease":true,"html_url":"https://github.com/r","body":"Notes","assets":[
                {"name":"Amplura-x64.exe","browser_download_url":"https://github.com/Amplura-x64.exe","size":1234},
                {"name":"amplura-updater-x64.exe","browser_download_url":"https://github.com/amplura-updater-x64.exe","size":567},
                {"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/SHA256SUMS.txt","size":200}
            ]},
            {"tag_name":"v0.1.2","draft":false,"prerelease":false,"html_url":"https://github.com/old","assets":[
                {"name":"Amplura-x64.exe","browser_download_url":"https://github.com/old.exe","size":999}
            ]}
        ]"#;
        let pre = pick_latest_release(json, "Amplura-x64.exe", "amplura-updater-x64.exe", true).unwrap();
        assert_eq!(pre.tag, "v0.1.3");
        assert!(pre.helper_url.is_some());
        assert!(pre.checksums_url.is_some());
        let stable = pick_latest_release(json, "Amplura-x64.exe", "amplura-updater-x64.exe", false).unwrap();
        assert_eq!(stable.tag, "v0.1.2");
    }

    #[test]
    fn parses_sha256sums_file() {
        let sums = "\
ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  Amplura-x64.exe
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 *out/Amplura-arm64.exe
";
        assert_eq!(
            parse_sha256sum(sums, "Amplura-x64.exe").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(
            parse_sha256sum(sums, "Amplura-arm64.exe").as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert_eq!(parse_sha256sum(sums, "missing.exe"), None);
    }

    #[test]
    fn parses_https_urls_only() {
        assert_eq!(
            parse_https_url("https://api.github.com/repos/a/b/releases?per_page=10"),
            Some(("api.github.com", 443, "/repos/a/b/releases?per_page=10"))
        );
        assert_eq!(parse_https_url("http://example.com/a"), None);
        assert_eq!(parse_https_url("https://user:pass@example.com/a"), None);
    }

    #[test]
    fn formats_uuid_v4_and_telemetry_payload() {
        let id = format_uuid_v4([0x12; 16]);
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
        let json: serde_json::Value =
            serde_json::from_str(&build_telemetry_payload(&id, "0.1.2", "x64", "win11")).unwrap();
        assert_eq!(json.as_object().unwrap().len(), 4);
        assert_eq!(json["version"], "0.1.2");
    }
}
