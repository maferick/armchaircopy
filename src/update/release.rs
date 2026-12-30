//! What a newer version is, and where it may come from. No network here.
//!
//! No text that GitHub sends is shown or opened. Only the version number, the size and the check sum are used, and the
//! addresses are made here from the version number.

use std::fmt;

use serde::Deserialize;

/// The page of the project.
pub const PROJECT: &str = "https://github.com/maferick/armchaircopy";
const NEWEST: &str = "https://api.github.com/repos/maferick/armchaircopy/releases/latest";
pub const PROGRAM: &str = "armchaircopy.exe";
pub const SUMS: &str = "SHA256SUMS.txt";

/// The program is about 25 MB. Anything far from that is something else.
const SIZES: std::ops::RangeInclusive<u64> = 1 << 20..=200 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    /// "0.10.0". Nothing else will do, so also no "0.5.0-beta".
    pub fn parse(s: &str) -> Option<Version> {
        let mut parts = s.split('.').map(|p| {
            let plain = !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && (p == "0" || !p.starts_with('0'));
            p.parse().ok().filter(|_| plain)
        });
        let v = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(Version(v))
    }

    pub fn own() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).expect("the version of this program")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

/// The newest version that is published.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    /// How large the program is. None if it has none that can be checked and put in place.
    pub size: Option<u64>,
}

/// Reads GitHub's answer about the newest version. None if there is nothing to use in it.
pub fn read_answer(json: &[u8]) -> Option<Release> {
    #[derive(Deserialize)]
    struct Answer {
        tag_name: String,
        // Both have to be there: without them this is not the answer that we know.
        draft: bool,
        prerelease: bool,
        assets: Vec<Asset>,
    }
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        size: u64,
    }
    let a: Answer = serde_json::from_slice(json).ok()?;
    if a.draft || a.prerelease {
        return None;
    }
    let version = Version::parse(a.tag_name.strip_prefix('v')?)?;
    let size = |name: &str| a.assets.iter().find(|x| x.name == name).map(|x| x.size);
    let size = size(PROGRAM).filter(|s| SIZES.contains(s) && size(SUMS).is_some());
    Some(Release { version, size })
}

/// The check sum of the program, from the list that is published with it.
pub fn read_sums(text: &[u8]) -> Option<[u8; 32]> {
    let text = std::str::from_utf8(text).ok()?;
    let mut sums = text.lines().filter_map(|l| {
        let (sum, name) = l.split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == PROGRAM).then_some(sum)
    });
    // Two for one file make no sense.
    let sum = sums.next().filter(|_| sums.next().is_none())?;
    if sum.len() != 64 || !sum.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&sum[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// What a trial build says after its version, so that it never passes for a version that was published.
pub const TRIAL: &str = if cfg!(feature = "trial") { " trial" } else { "" };

/// Where new versions come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Feed {
    GitHub,
    /// For a test: a pretend GitHub on this PC, at this port. As the real one, it may send us on to one other host for the files:
    /// the same port at 127.0.0.2, which is this PC as well.
    Pretend(u16),
}

/// An address that may be asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Feed {
    /// Only this PC itself will do.
    pub fn pretend(url: &str) -> Option<Feed> {
        let port = url.strip_prefix("http://127.0.0.1:")?;
        port.bytes().all(|b| b.is_ascii_digit()).then(|| port.parse().ok().map(Feed::Pretend))?
    }

    pub fn newest(self) -> String {
        match self {
            Feed::GitHub => NEWEST.into(),
            Feed::Pretend(port) => format!("http://127.0.0.1:{port}/releases/latest"),
        }
    }

    pub fn file(self, v: Version, name: &str) -> String {
        match self {
            Feed::GitHub => format!("{PROJECT}/releases/download/v{v}/{name}"),
            Feed::Pretend(port) => format!("http://127.0.0.1:{port}/releases/download/v{v}/{name}"),
        }
    }

    /// Takes an address apart if it is one that we may go to, also when GitHub sends us on: https, and a host of GitHub.
    /// A pretend one has its own two.
    pub fn allowed(self, url: &str) -> Option<Address> {
        if url.len() > 8000 || !url.bytes().all(|b| b.is_ascii_graphic()) || url.contains('\\') {
            return None;
        }
        let (scheme, rest) = url.split_once("://")?;
        let cut = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (place, path) = rest.split_at(cut);
        let path = path.split('#').next().filter(|p| p.starts_with('/'))?.to_string();
        let place = place.to_ascii_lowercase();
        if let Feed::Pretend(port) = self {
            let host = place.strip_suffix(&format!(":{port}")).filter(|h| ["127.0.0.1", "127.0.0.2"].contains(h))?;
            return scheme.eq_ignore_ascii_case("http").then(|| Address { https: false, host: host.into(), port, path });
        }
        let host = place.strip_suffix(":443").unwrap_or(&place);
        let plain = host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
        let theirs = ["github.com", "githubusercontent.com"].iter().any(|d| host == *d || host.strip_suffix(d).is_some_and(|sub| sub.len() > 1 && sub.ends_with('.')));
        let good = scheme.eq_ignore_ascii_case("https") && plain && theirs;
        good.then(|| Address { https: true, host: host.into(), port: 443, path })
    }
}

/// The page that tells what is new, for the browser of the user.
pub fn page(v: Option<Version>) -> String {
    v.map_or(format!("{PROJECT}/releases"), |v| format!("{PROJECT}/releases/tag/v{v}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In the form of a real answer of api.github.com, shortened, and with other numbers.
    const ANSWER: &str = r#"{
      "url": "https://api.github.com/repos/maferick/armchaircopy/releases/1",
      "id": 1, "author": {"login": "maferick", "type": "User"},
      "tag_name": "v0.10.0", "target_commitish": "main", "name": "Armchair Copy 0.10.0",
      "draft": false, "immutable": false, "prerelease": false,
      "assets": [
        {"id": 1, "name": "SHA256SUMS.txt", "state": "uploaded", "size": 180, "digest": "sha256:11"},
        {"id": 2, "name": "armchaircopy.exe", "state": "uploaded", "size": 24600000, "digest": null},
        {"id": 3, "name": "armchaircopy-setup.exe", "state": "uploaded", "size": 9000000}],
      "body": "What is new"}"#;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn versions_are_numbers() {
        assert!(v("0.10.0") > v("0.9.0") && v("1.0.0") > v("0.99.99") && v("0.5.1") > v("0.5.0"));
        assert_eq!(v("0.10.0").to_string(), "0.10.0");
        for junk in ["", "1", "1.2", "1.2.3.4", "v1.2.3", "1.2.3-beta", "1.2.x", "1..3", "+1.2.3", " 1.2.3", "01.2.3", "1.2.99999999999"] {
            assert_eq!(Version::parse(junk), None, "{junk}");
        }
        Version::own();
    }

    #[test]
    fn only_a_published_version_counts() {
        let changed = |from: &str, to: &str| {
            assert!(ANSWER.contains(from));
            read_answer(ANSWER.replace(from, to).as_bytes())
        };
        let good = Release { version: v("0.10.0"), size: Some(24_600_000) };
        assert_eq!(read_answer(ANSWER.as_bytes()), Some(good));
        assert_eq!(changed(r#""draft": false"#, r#""draft": true"#), None);
        assert_eq!(changed(r#""draft": false,"#, ""), None);
        assert_eq!(changed(r#""prerelease": false"#, r#""prerelease": true"#), None);
        assert_eq!(changed(r#""tag_name": "v0.10.0""#, r#""tag_name": "nightly""#), None);
        for (from, to) in [("24600000", "12"), ("24600000", "99999999999"), ("SHA256SUMS.txt", "other.txt"), ("armchaircopy.exe", "other.exe")] {
            assert_eq!(changed(from, to), Some(Release { size: None, ..good }), "{to}");
        }
        for junk in [&b""[..], b"[]", b"null", b"<html>", b"\xff\xfe", br#"{"message":"Not Found"}"#, &ANSWER.as_bytes()[..500]] {
            assert_eq!(read_answer(junk), None);
        }
    }

    #[test]
    fn the_list_of_check_sums() {
        let (a, b) = ("0c".repeat(32), "ab".repeat(32));
        let is = |text: String| read_sums(text.as_bytes()).map(|s| s[0]);
        assert_eq!(is(format!("{b}  armchaircopy-setup.exe\n{a}  armchaircopy.exe\n")), Some(0x0c));
        assert_eq!(is(format!("{a} *armchaircopy.exe\r\n")), Some(0x0c));
        for bad in [String::new(), format!("{b}  armchaircopy-setup.exe\n"), format!("{a}  armchaircopy.exe\n{b}  armchaircopy.exe\n"), format!("{}  armchaircopy.exe", &a[1..]), format!("{}  armchaircopy.exe", a.replace("0c", "é"))] {
            assert_eq!(is(bad.clone()), None, "{bad}");
        }
        assert_eq!(read_sums(b"\xff\xfe"), None);
    }

    #[test]
    fn only_github_over_https() {
        let g = Feed::GitHub;
        for good in [g.newest(), g.file(v("0.5.0"), PROGRAM), "https://release-assets.githubusercontent.com/a/1?sp=r&sig=a%2Bb".into(), "HTTPS://GitHub.com:443/a".into()] {
            assert!(g.allowed(&good).is_some_and(|a| a.https && a.port == 443), "{good}");
        }
        let a = g.allowed("https://github.com/a/b?c=d#e").unwrap();
        assert_eq!((a.host.as_str(), a.path.as_str()), ("github.com", "/a/b?c=d"));
        for bad in [
            "http://github.com/a",
            "https://github.com:8443/a",
            "https://github.com.example.org/a",
            "https://notgithub.com/a",
            "https://.github.com/a",
            "https://github.com@example.org/a",
            "https://example.org/github.com/",
            "https://example.org?github.com/",
            "https://example.org\\.github.com/a",
            "https://github.com",
            "//github.com/a",
            "ftp://github.com/a",
            "https://github.com/a b",
            "http://127.0.0.1:8000/a",
            "",
        ] {
            assert_eq!(g.allowed(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_pretend_one_is_only_this_pc() {
        let p = Feed::pretend("http://127.0.0.1:8123").unwrap();
        assert!(p.allowed(&p.newest()).is_some_and(|a| !a.https && a.port == 8123));
        for bad in ["http://127.0.0.1:8124/a", "http://10.0.0.1:8123/a", "https://github.com/a", "http://127.0.0.1:8123@example.org/a"] {
            assert_eq!(p.allowed(bad), None);
        }
        for bad in ["http://10.0.0.1:8123", "http://127.0.0.1", "http://127.0.0.1:8123@example.org", "https://github.com", "http://127.0.0.1:99999", "http://127.0.0.1:"] {
            assert_eq!(Feed::pretend(bad), None);
        }
    }
}
