//! IANA's top-level domains, embedded from `tlds.json` at compile time.

use std::collections::HashSet;
use std::sync::OnceLock;

/// `{"source": "...", "tlds": ["aaa", ...]}`: names in lower case, the
/// internationalized ones both as punycode and in Unicode, none needing a
/// JSON escape (a test checks this against a full JSON parser).
static JSON: &str = include_str!("tlds.json");

fn names() -> impl Iterator<Item = &'static str> {
    let list = JSON
        .split_once("\"tlds\"")
        .and_then(|(_, rest)| rest.split_once('['))
        .and_then(|(_, rest)| rest.split_once(']'))
        .map_or("", |(list, _)| list);
    list.split(',')
        .map(|item| item.trim().trim_matches('"'))
        .filter(|name| !name.is_empty())
}

/// Is `name` (lower case) a top-level domain?
pub(crate) fn is_tld(name: &str) -> bool {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| names().collect()).contains(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_reads_the_same_as_a_json_parser() {
        let parsed: serde_json::Value = serde_json::from_str(JSON).unwrap();
        let expected: Vec<&str> = parsed["tlds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(expected.len() > 1400);
        assert_eq!(names().collect::<Vec<_>>(), expected);
        assert!(is_tld("com") && is_tld("xn--p1ai") && is_tld("рф"));
        assert!(!is_tld("txt") && !is_tld("") && !is_tld("COM"));
    }
}
