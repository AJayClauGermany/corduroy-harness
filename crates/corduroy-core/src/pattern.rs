//! Glob patterns shared by capability scopes and event subscriptions.

use alloc::format;
use alloc::string::String;
use core::fmt;

/// A glob over names made of segments: `*` matches within one, `**` any number of them.
///
/// * `/` divides a path, a topic, a model's name and a session's id into segments, and `.` a
///   host name ([`matches_host`](Self::matches_host)).
/// * `*` matches any run of characters within one segment, including none. `**`, a segment by
///   itself, matches any number of segments, including none: `/work/*` is what lies directly
///   in `/work`, and `/work/**` is `/work` and everything below it.
/// * A `*` by itself matches everything. Where a resource has two parts, written
///   `<session>:<topic>` or `<service>:<method>`, each part of a pattern written so is read by
///   itself: `*:message` is that topic in every session.
/// * There is no other syntax: every other character, `?` and `[` among them, matches itself.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pattern(String);

impl Pattern {
    /// Create a pattern from its textual form.
    #[must_use]
    pub fn new(pattern: impl Into<String>) -> Self {
        Self(pattern.into())
    }

    /// The pattern that matches everything.
    #[must_use]
    pub fn any() -> Self {
        Self::new("*")
    }

    /// The textual form this pattern was created from.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `value`, divided by `/`, matches this pattern.
    #[must_use]
    pub fn matches(&self, value: &str) -> bool {
        in_parts(&self.0, value, |pattern, value| {
            pattern == "*" || segments(pattern, value, '/', run)
        })
    }

    /// Whether the host name `host`, divided by `.`, matches this pattern.
    ///
    /// A wildcard stands for whole labels: `*.example.org` is one label before
    /// `example.org`, and `**.example.org` is `example.org` and every name under it. A label
    /// with a `*` beside other characters matches nothing ([`host_flaw`](Self::host_flaw)).
    #[must_use]
    pub fn matches_host(&self, host: &str) -> bool {
        self.0 == "*" || segments(&self.0, host, '.', label)
    }

    /// Whether this pattern, one of a secret's, names `host` at `port`.
    ///
    /// A pattern with a port (`example.org:8443`, `[::1]:8080`) names that port alone, and one
    /// without names the host name where `usual` says the port need not be named. A `*` by
    /// itself is everything, every port included.
    pub(crate) fn names(&self, host: &str, port: u16, usual: bool) -> bool {
        self.0 == "*" || self.at_port(port, usual, |pattern| pattern.matches_host(host))
    }

    /// As [`names`](Self::names), read as a `deny` is ([`denies`](Self::denies)): one without a
    /// port keeps out every port.
    pub(crate) fn denies_at(&self, host: &str, port: u16) -> bool {
        self.0 == "*" || self.at_port(port, true, |pattern| pattern.denies(host))
    }

    /// Whether the host name this pattern holds passes `host`, and its port is `port`, or it
    /// has none and `unsaid` lets that be.
    fn at_port(&self, port: u16, unsaid: bool, host: impl Fn(&Self) -> bool) -> bool {
        let (name, said) = split_port(&self.0);
        said.map_or(unsaid, |said| port_of(said) == Some(port)) && host(&Self::new(name))
    }

    /// Why this cannot say where a secret may be sent, if it cannot: a host name, or a pattern
    /// over them, and a port if it needs one ([`host_flaw`](Self::host_flaw)).
    #[must_use]
    pub fn address_flaw(&self) -> Option<String> {
        let (host, port) = split_port(&self.0);
        if port.is_some_and(|port| port_of(port).is_none()) {
            return Some(format!(
                "`{}`: a port is a number from 1 to 65535, after the host name's `:`",
                self.0
            ));
        }
        if host.is_empty() || host.contains(['[', ']']) {
            return Some(format!("`{}` names no host", self.0));
        }
        Self::new(host).host_flaw()
    }

    /// Whether `value` matches this pattern as a `deny` reads it: as
    /// [`matches`](Self::matches) or [`matches_host`](Self::matches_host) does, and with `*`
    /// matching any run of characters besides, across segments too.
    ///
    /// A `deny` that reached less than its writer thought would let through what they meant to
    /// keep out, and one that reaches more only refuses. `*` once crossed segments, so a `deny`
    /// written then still keeps out all it did.
    pub(crate) fn denies(&self, value: &str) -> bool {
        run(&self.0, value) || self.matches(value) || self.matches_host(value)
    }

    /// Whether this pattern matches everything `other` does, both divided by `/`.
    ///
    /// It says yes only where that is certain, so that what is given by one answer is never
    /// more than was meant.
    #[must_use]
    pub fn covers(&self, other: &Self) -> bool {
        self.0 == "*"
            || self.0.contains(':') == other.0.contains(':')
                && in_parts(&self.0, &other.0, |pattern, other| {
                    pattern == "*" || segments(pattern, spelled(other), '/', wider)
                })
    }

    /// Whether this pattern matches every host name `other` does.
    #[must_use]
    pub fn covers_host(&self, other: &Self) -> bool {
        self.0 == "*"
            || segments(&self.0, spelled(&other.0), '.', |pattern, other| {
                other != "**" && label(pattern, other)
            })
    }

    /// Why this cannot be a pattern, if it cannot: `**` stands beside other characters.
    #[must_use]
    pub fn flaw(&self) -> Option<String> {
        self.0
            .split(['/', ':'])
            .find(|segment| segment.contains("**") && *segment != "**")
            .map(|segment| {
                format!(
                    "`{}`: `**` is a whole segment, so write `*` in `{segment}`",
                    self.0
                )
            })
    }

    /// Why this cannot be a pattern over host names, if it cannot: a wildcard stands beside
    /// other characters in a label, as in `*example.org`, which would reach
    /// `evilexample.org`.
    #[must_use]
    pub fn host_flaw(&self) -> Option<String> {
        self.0
            .split('.')
            .find(|label| label.contains('*') && !matches!(*label, "*" | "**"))
            .map(|label| {
                format!(
                    "`{}`: in a host name `*` is a whole label and `**` any number of them, \
                     and `{label}` is neither",
                    self.0
                )
            })
    }
}

/// A host name and the port after it, if there is one. An IPv6 address with a port is in
/// brackets (`[::1]:8080`), and one without may be bare.
#[must_use]
pub fn split_port(address: &str) -> (&str, Option<&str>) {
    if let Some((host, rest)) = address
        .strip_prefix('[')
        .and_then(|bracketed| bracketed.split_once(']'))
    {
        // What follows the bracket is a port or nothing: anything else is no port, and is
        // kept so that it is refused as one.
        let port = rest.strip_prefix(':').unwrap_or(rest);
        return (host, (!rest.is_empty()).then_some(port));
    }
    match address.split_once(':') {
        Some((host, port)) if !port.contains(':') => (host, Some(port)),
        _ => (address, None),
    }
}

/// The port `digits` say, if they say one.
#[must_use]
pub fn port_of(digits: &str) -> Option<u16> {
    let plain = digits.bytes().all(|byte| byte.is_ascii_digit());
    digits.parse().ok().filter(|port| plain && *port != 0)
}

/// `pattern` as [`segments`] is to read it where it is what is matched: a `*` by itself is
/// everything, which `**` says.
fn spelled(pattern: &str) -> &str {
    if pattern == "*" { "**" } else { pattern }
}

/// Match a pattern in two parts, divided by its first `:`, part by part with `matches`, and
/// one with no `:` whole.
fn in_parts(pattern: &str, value: &str, matches: impl Fn(&str, &str) -> bool) -> bool {
    match (pattern.split_once(':'), value.split_once(':')) {
        (Some((whole, part)), Some((of, at))) => matches(whole, of) && matches(part, at),
        (Some(_), None) => false,
        (None, _) => matches(pattern, value),
    }
}

/// Whether the segments of `value` match those of `pattern`: `**` any number of them, and
/// every other one of its own by `one`.
fn segments(pattern: &str, value: &str, divider: char, one: impl Fn(&str, &str) -> bool) -> bool {
    let (mut wanted, mut found) = (pattern.split(divider), value.split(divider));
    // Where the last `**` stood, and what is left to try it on: one more segment each time
    // what follows it does not match.
    let mut retry = None;
    loop {
        let matched = match wanted.next() {
            Some("**") => {
                retry = Some((wanted.clone(), found.clone()));
                continue;
            }
            Some(segment) => found.next().is_some_and(|value| one(segment, value)),
            None if found.next().is_none() => return true,
            None => false,
        };
        if !matched {
            let Some((after, mut rest)) = retry else {
                return false;
            };
            if rest.next().is_none() {
                return false;
            }
            (wanted, found) = (after.clone(), rest.clone());
            retry = Some((after, rest));
        }
    }
}

/// Whether one label of a host name matches: a wildcard only as a whole label.
fn label(pattern: &str, value: &str) -> bool {
    pattern == "*" || (pattern == value && !pattern.contains('*'))
}

/// Whether the segment `pattern` matches all that the segment `other` of a pattern does.
fn wider(pattern: &str, other: &str) -> bool {
    other != "**" && run(pattern, other)
}

/// Whether `value` matches `pattern` with each `*` any run of characters.
fn run(pattern: &str, value: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(first) = parts.next() else {
        return value.is_empty();
    };
    let Some(mut rest) = value.strip_prefix(first) else {
        return false;
    };
    let Some(last) = parts.next_back() else {
        // No `*` at all: the pattern is a literal.
        return rest.is_empty();
    };
    for part in parts {
        let Some((_, after)) = rest.split_once(part) else {
            return false;
        };
        rest = after;
    }
    rest.ends_with(last)
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for Pattern {
    fn from(pattern: &str) -> Self {
        Self::new(pattern)
    }
}

impl From<String> for Pattern {
    fn from(pattern: String) -> Self {
        Self::new(pattern)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, value: &str) -> bool {
        Pattern::new(pattern).matches(value)
    }

    fn reaches(pattern: &str, host: &str) -> bool {
        Pattern::new(pattern).matches_host(host)
    }

    #[test]
    fn literals_match_only_themselves() {
        assert!(matches("tool/call", "tool/call"));
        assert!(!matches("tool/call", "tool/called"));
        assert!(!matches("tool/call", "tool"));
        assert!(matches("", ""));
        assert!(!matches("", "x"));
        // `?` and `[` are ordinary characters.
        assert!(matches("app/[slug]/page.tsx", "app/[slug]/page.tsx"));
        assert!(!matches("a?c", "abc"));
    }

    #[test]
    fn a_star_stays_within_a_segment_unless_it_is_alone() {
        assert!(matches("*", ""));
        assert!(matches("*", "anything/at:all"));
        assert!(matches("/work/*", "/work/b.txt"));
        assert!(!matches("/work/*", "/work/a/b.txt"));
        assert!(!matches("/work/*", "/work"));
        assert!(!matches("/work/*", "/workshop/a"));
        assert!(matches("/work/*/b.txt", "/work/a/b.txt"));
        assert!(!matches("*.md", "notes/SKILL.md"));
        assert!(matches("main/claude-*", "main/claude-opus-5-6"));
    }

    #[test]
    fn two_stars_match_any_number_of_segments() {
        for value in ["/work", "/work/a", "/work/a/b.txt"] {
            assert!(matches("/work/**", value), "{value}");
        }
        assert!(!matches("/work/**", "/workshop/a"));
        assert!(!matches("/work/**", "/"));
        assert!(matches("/**", "/") && matches("**", "a/b") && matches("**", ""));
        for value in ["/w/.env", "/w/a/.env", "/w/a/b/.env"] {
            assert!(matches("/w/**/*.env", value), "{value}");
        }
        assert!(!matches("/w/**/*.env", "/w/a/.env/b"));
        assert!(matches("a/**/b/**/c", "a/b/x/b/y/c"));
        assert!(!matches("a/**/b/**/c", "a/x/c"));
    }

    #[test]
    fn several_stars_match_in_order() {
        assert!(matches("a*b*c", "a-b-c"));
        assert!(matches("a*b*c", "abc"));
        assert!(!matches("a*b*c", "a-c-b"));
        // The suffix may not reuse text the middle already consumed.
        assert!(!matches("a*bc*c", "abc"));
    }

    #[test]
    fn each_part_of_a_resource_in_two_is_read_by_itself() {
        assert!(matches("*:message", "main/2:message"));
        assert!(matches("main:*", "main:tool/result"));
        assert!(!matches("main:*", "main/2:tool/result"));
        assert!(matches("main/**:tool/*", "main/2/1:tool/result"));
        assert!(!matches("*:message", "message"));
        // A model's name may hold a `:` the pattern does not.
        assert!(matches("ollama/*", "ollama/qwen3:8b"));
    }

    #[test]
    fn a_wildcard_in_a_host_name_is_whole_labels() {
        assert!(reaches("*.example.org", "api.example.org"));
        assert!(!reaches("*.example.org", "a.b.example.org"));
        assert!(!reaches("*.example.org", "example.org"));
        for host in ["example.org", "api.example.org", "a.b.example.org"] {
            assert!(reaches("**.example.org", host), "{host}");
        }
        assert!(!reaches("**.example.org", "evilexample.org"));
        assert!(!reaches("*example.org", "evilexample.org"));
        assert!(reaches("*", "a.b") && reaches("::1", "::1"));
    }

    #[test]
    fn a_port_is_named_or_is_the_usual_one() {
        let names = |pattern: &str, host: &str, port: u16, usual: bool| {
            Pattern::new(pattern).names(host, port, usual)
        };
        assert!(names("a.org", "a.org", 443, true));
        assert!(!names("a.org", "a.org", 8443, false));
        assert!(names("a.org:8443", "a.org", 8443, false));
        assert!(!names("a.org:8443", "a.org", 443, true));
        assert!(names("*.a.org:8443", "x.a.org", 8443, false));
        // A wildcard at the end is a label, and does not take a port in.
        assert!(!names("a.*", "a.org", 8443, false));
        assert!(names("*", "a.org", 8443, false));
        assert!(names("::1", "::1", 80, true) && names("[::1]", "::1", 80, true));
        assert!(names("[::1]:8080", "::1", 8080, false));
        assert!(!names("[::1]:8080", "::1", 80, true));

        assert!(Pattern::new("a.org").denies_at("a.org", 8443));
        assert!(!Pattern::new("a.org:81").denies_at("a.org", 443));

        let flaw = |pattern: &str| Pattern::new(pattern).address_flaw();
        for fine in ["*", "a.org", "**.a.org:8443", "::1", "[::1]:80", "[::1]"] {
            assert_eq!(flaw(fine), None, "{fine}");
        }
        for bad in [
            "a.org:",
            "a.org:0",
            "a.org:+1",
            "a.org:65536",
            "a.org:*",
            ":443",
            "[::1]80x",
            "[::1",
            "*a.org:1",
        ] {
            assert!(flaw(bad).is_some(), "{bad}");
        }
    }

    #[test]
    fn a_deny_reaches_all_it_ever_did_and_all_it_says_now() {
        let denies = |pattern: &str, value: &str| Pattern::new(pattern).denies(value);
        assert!(denies("/w/.git/*", "/w/.git/hooks/pre-commit"));
        assert!(denies("*.env", "/w/a/.env"));
        assert!(denies("*.example.org", "a.b.example.org"));
        assert!(denies("/w/.git/**", "/w/.git"));
        assert!(denies("**.example.org", "example.org"));
        assert!(!denies("/w/.git/*", "/w/.github"));
    }

    #[test]
    fn a_wildcard_beside_other_characters_is_a_flaw_where_it_must_be_whole() {
        let flaw = |pattern: &str| Pattern::new(pattern).flaw();
        let host = |pattern: &str| Pattern::new(pattern).host_flaw();
        assert!(flaw("/w/a**b").is_some_and(|why| why.contains("write `*` in `a**b`")));
        assert!(flaw("/w/***").is_some());
        for fine in ["*", "**", "/w/**", "/w/**/*.rs", "*:tool/*", "**:message"] {
            assert_eq!(flaw(fine), None);
        }
        assert!(host("*example.org").is_some() && host("api-*.example.org").is_some());
        for fine in ["*", "*.example.org", "**.example.org", "example.org"] {
            assert_eq!(host(fine), None);
        }
    }

    #[test]
    fn a_pattern_covers_another_only_where_it_matches_all_the_other_does() {
        let covers = |a: &str, b: &str| Pattern::new(a).covers(&Pattern::new(b));
        for (wide, narrow) in [
            ("/w/**", "/w/**"),
            ("/w/**", "/w/*"),
            ("/w/**", "/w/src/**/*.rs"),
            ("/w/*", "/w/a*"),
            ("*", "a:b/**"),
            ("**", "*"),
            ("*:message", "main/**:message"),
        ] {
            assert!(covers(wide, narrow), "{wide} {narrow}");
        }
        for (narrow, wide) in [
            ("/w/*", "/w/**"),
            ("/w/*", "*"),
            ("/w/a*", "/w/*"),
            ("/w/*/**", "/w/**"),
            ("a/*", "a/x:*"),
            ("main:*", "*:*"),
        ] {
            assert!(!covers(narrow, wide), "{narrow} {wide}");
        }
        let hosts = |a: &str, b: &str| Pattern::new(a).covers_host(&Pattern::new(b));
        assert!(hosts("**.a.org", "*.a.org") && hosts("*.a.org", "x.a.org"));
        assert!(!hosts("*.a.org", "**.a.org") && !hosts("*.a.org", "*"));
    }
}
