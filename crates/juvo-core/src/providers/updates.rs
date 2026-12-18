//! Is there a newer Juvo? One question to GitHub's public list of Juvo's
//! releases, asked only when the user presses the button or has switched
//! the daily check on. Nothing about the user or the computer is sent
//! beyond what any web request carries. Juvo never installs anything by
//! itself: it says a newer version exists and where to get it.

use std::io::Read;
use std::time::Duration;

use serde_json::Value;

use super::base_url::Place;
use super::http;

const LATEST: &str = "https://api.github.com/repos/Yash-Koladiya30/Juvo/releases/latest";
/// Where the user gets a release. Fixed: never taken from an answer.
pub const RELEASES_PAGE: &str = "https://github.com/Yash-Koladiya30/Juvo/releases";
const MAX_BODY: u64 = 256 << 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheck {
    /// This is the newest release, or newer than it.
    Current,
    Newer(String),
    /// Juvo has no release yet.
    NoRelease,
    /// No connection, or an answer that made no sense.
    Failed,
}

/// The numbers in a version such as `v1.4.0` or `1.4`. A suffix after the
/// numbers (`-beta.1`) is left out. `None` if it does not start with one.
fn numbers(version: &str) -> Option<Vec<u32>> {
    let core = version.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+']).next().unwrap_or_default();
    let parts: Option<Vec<u32>> = core.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty() && p.len() <= 4)
}

/// Whether `latest` is a newer version than `current`.
pub fn is_newer(current: &str, latest: &str) -> bool {
    let (Some(mut a), Some(mut b)) = (numbers(current), numbers(latest)) else {
        return false;
    };
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    b > a
}

/// What an answer from the release list means for this version.
fn judge(current: &str, status: u16, body: &[u8]) -> UpdateCheck {
    match status {
        200 => {}
        404 => return UpdateCheck::NoRelease,
        _ => return UpdateCheck::Failed,
    }
    let Ok(answer) = serde_json::from_slice::<Value>(body) else {
        return UpdateCheck::Failed;
    };
    let Some(tag) = answer["tag_name"].as_str().filter(|t| numbers(t).is_some()) else {
        return UpdateCheck::Failed;
    };
    if is_newer(current, tag) {
        UpdateCheck::Newer(tag.trim_start_matches(['v', 'V']).to_owned())
    } else {
        UpdateCheck::Current
    }
}

pub fn check(current: &str) -> UpdateCheck {
    check_at(LATEST, current)
}

fn check_at(url: &str, current: &str) -> UpdateCheck {
    let wait = Duration::from_secs(10);
    let agent = http::agent(Place::Internet, wait, wait);
    let Ok(resp) = agent
        .get(url)
        .header("accept", "application/vnd.github+json")
        .call()
    else {
        return UpdateCheck::Failed;
    };
    let status = resp.status().as_u16();
    let mut body = Vec::new();
    if resp
        .into_body()
        .into_reader()
        .take(MAX_BODY)
        .read_to_end(&mut body)
        .is_err()
    {
        return UpdateCheck::Failed;
    }
    judge(current, status, &body)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::providers::test_server::{Answer, TestServer};

    #[test]
    fn versions_compare_by_their_numbers() {
        assert!(is_newer("0.1.0", "0.2.0"));
        assert!(is_newer("0.9.9", "v1.0.0"));
        assert!(is_newer("1.2", "1.2.1"));
        assert!(is_newer("0.1.0", "0.10.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "v0.2"));
        assert!(!is_newer("1.0.0", "0.9.0"));
        // Not a version: never "newer".
        assert!(!is_newer("0.1.0", "latest"));
        assert!(!is_newer("0.1.0", ""));
        assert!(!is_newer("dev", "9.9.9"));
        // A suffix does not count.
        assert!(!is_newer("1.0.0", "1.0.0-beta.2"));
    }

    #[test]
    fn answers_are_judged() {
        let body = |v: Value| v.to_string().into_bytes();
        assert_eq!(
            judge("0.1.0", 200, &body(json!({"tag_name": "v0.3.0"}))),
            UpdateCheck::Newer("0.3.0".into())
        );
        assert_eq!(
            judge("0.3.0", 200, &body(json!({"tag_name": "v0.3.0"}))),
            UpdateCheck::Current
        );
        assert_eq!(judge("0.1.0", 404, b"{}"), UpdateCheck::NoRelease);
        assert_eq!(judge("0.1.0", 500, b""), UpdateCheck::Failed);
        assert_eq!(judge("0.1.0", 200, b"not json"), UpdateCheck::Failed);
        assert_eq!(
            judge("0.1.0", 200, &body(json!({"tag_name": "nightly"}))),
            UpdateCheck::Failed
        );
    }

    #[test]
    fn asks_the_release_list_once_and_sends_nothing_of_the_users() {
        let server = TestServer::start(|_| Answer::json(&json!({"tag_name": "v2.0.0"})));
        let url = format!("{}/releases/latest", server.url);
        assert_eq!(check_at(&url, "0.1.0"), UpdateCheck::Newer("2.0.0".into()));
        let asked = server.requests();
        assert_eq!(asked.len(), 1);
        assert_eq!(
            (asked[0].method.as_str(), asked[0].path.as_str()),
            ("GET", "/releases/latest")
        );
        assert!(asked[0].raw.is_empty());
        assert!(asked[0].header("authorization").is_none());
    }

    #[test]
    fn no_connection_is_a_failure_not_good_news() {
        assert_eq!(
            check_at("http://127.0.0.1:9/x", "0.1.0"),
            UpdateCheck::Failed
        );
    }
}
