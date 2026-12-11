//! Finding links in plain text.
//!
//! The Python reference describes these shapes with regular expressions that
//! look behind and ahead. Here each is a hand-written scanner that gives the
//! same matches and reads every character a bounded number of times, so the
//! work grows in step with the length of the text whatever it holds.

use crate::chars::{is_alnum, is_name_byte, is_space, is_word, starts_with_ci};
use crate::parse::{absolute, classify, Target};
use crate::tlds::is_tld;

/// Characters a link does not end with.
const TRAILING: [char; 12] = [
    '.', ',', ';', ':', '!', '?', '\'', '"', '\u{bb}', '\u{201d}', '\u{2019}', '>',
];

/// What stands for the dot in a spaced-out link, besides "[.]", "(.)" and "dot".
const DOTS: [char; 9] = [
    '.', ',', '\u{b7}', '\u{2027}', '\u{2022}', '\u{2219}', '\u{2024}', '\u{3002}', '\u{ff0e}',
];

/// Invisible characters dropped before looking for spaced-out links.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{ad}' | '\u{34f}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{feff}'
    )
}

/// May a link go on with `c`? Not through whitespace, "<", ">" or a quote.
fn in_url(c: char) -> bool {
    !(is_space(c) || matches!(c, '<' | '>' | '"'))
}

/// Where the run of link characters starting at `from` ends.
fn url_run(text: &str, from: usize) -> usize {
    text[from..]
        .find(|c| !in_url(c))
        .map_or(text.len(), |n| from + n)
}

/// A domain label at `at`: a letter or digit, then up to 62 letters, digits
/// or hyphens. Returns where it ends (after at most 63 characters).
fn label(text: &str, at: usize) -> Option<usize> {
    let mut chars = text[at..].char_indices();
    let (_, first) = chars.next()?;
    if !is_alnum(first) {
        return None;
    }
    for (count, (i, c)) in chars.enumerate() {
        if count == 62 || !(is_alnum(c) || c == '-') {
            return Some(at + i);
        }
    }
    Some(text.len())
}

/// A host at `at`: one or more labels each followed by a dot, then a last
/// label. Returns where the last label starts and ends.
///
/// Mirrors the greedy pattern `(?:LABEL\.)+LABEL`: it takes every "label."
/// it can, and when no label follows the last dot it gives that dot back
/// ("a.b." is the host "a.b").
fn host(text: &str, at: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut dotted = 0;
    let mut previous = at;
    let mut next = at;
    loop {
        match label(text, next) {
            Some(end) if bytes.get(end) == Some(&b'.') => {
                dotted += 1;
                previous = next;
                next = end + 1;
            }
            Some(end) if dotted >= 1 => return Some((next, end)),
            None if dotted >= 2 => return Some((previous, next - 1)),
            _ => return None,
        }
    }
}

/// A link with a scheme at `at`: "http://", "https://", "tg://", "ton://" or
/// "tg:" before a letter, then everything up to whitespace.
fn scheme_url(text: &str, at: usize) -> Option<usize> {
    let rest = &text[at..];
    let prefix = ["https://", "http://", "tg://", "ton://"]
        .iter()
        .find(|p| starts_with_ci(rest, p))
        .map(|p| p.len())
        .filter(|&n| rest[n..].starts_with(in_url))
        .or_else(|| {
            let letter = rest.as_bytes().get(3).is_some_and(u8::is_ascii_alphabetic);
            (starts_with_ci(rest, "tg:") && letter).then_some(3)
        })?;
    Some(url_run(text, at + prefix))
}

/// A link without a scheme at `at`: a host, then maybe a port and a path.
fn bare_url(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let (_, mut end) = host(text, at)?;
    if bytes.get(end) == Some(&b':') {
        let digits = bytes[end + 1..]
            .iter()
            .take(5)
            .take_while(|b| b.is_ascii_digit())
            .count();
        if digits > 0 {
            end += 1 + digits;
        }
    }
    if matches!(bytes.get(end), Some(b'/' | b'?' | b'#')) {
        end = url_run(text, end + 1);
    }
    Some(end)
}

/// May a link start right after `prev`? Not inside a word, an email address,
/// a path or another link.
fn glued(prev: Option<char>) -> bool {
    prev.is_some_and(|p| is_word(p) || matches!(p, '@' | '.' | '/' | ':' | '-'))
}

/// `url` without the punctuation that follows a link in a sentence, and
/// without closing brackets that were never opened inside it.
fn trim(url: &str) -> &str {
    let count = |c: char| url.matches(c).count();
    let (round, square) = (count('('), count('['));
    let (mut round_closed, mut square_closed) = (count(')'), count(']'));
    let mut url = url;
    while let Some(last) = url.chars().next_back() {
        if last == ')' && round < round_closed {
            round_closed -= 1;
        } else if last == ']' && square < square_closed {
            square_closed -= 1;
        } else if !TRAILING.contains(&last) {
            break;
        }
        url = &url[..url.len() - last.len_utf8()];
    }
    url
}

/// Links written in `text`, in order: each URL (with a scheme) and what it
/// points to.
pub(crate) fn visible_links(text: &str) -> Vec<(String, Target)> {
    let mut out = Vec::new();
    let mut prev = None;
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let end = if glued(prev) {
            None
        } else {
            scheme_url(text, at).or_else(|| bare_url(text, at))
        };
        let Some(end) = end else {
            prev = Some(c);
            at += c.len_utf8();
            continue;
        };
        let raw = trim(&text[at..end]);
        prev = text[..end].chars().next_back();
        at = end;
        if !raw.contains("://") && !starts_with_ci(raw, "tg:") {
            // A bare domain counts only when it ends in a real top-level domain.
            let known = host(raw, 0).is_some_and(|(start, end)| is_tld(&raw[start..end].to_lowercase()));
            if !known {
                continue;
            }
        }
        let url = absolute(raw);
        let target = classify(&url);
        out.push((url, target));
    }
    out
}

/// Usernames written as @mentions in `text`, in order.
pub(crate) fn mentions(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut prev = None;
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let start = at + 1;
        let free = !prev.is_some_and(|p| is_word(p) || matches!(p, '@' | '/' | '.'));
        if c == '@' && free && bytes.get(start).is_some_and(u8::is_ascii_alphabetic) {
            // 4 to 32 characters, and the name must end there.
            let len = bytes[start..]
                .iter()
                .take(33)
                .take_while(|&&b| is_name_byte(b))
                .count();
            let end = start + len;
            let ends = !text[end..].chars().next().is_some_and(is_word);
            if (4..=32).contains(&len) && ends {
                out.push(&text[start..end]);
                prev = Some(bytes[end - 1] as char);
                at = end;
                continue;
            }
        }
        prev = Some(c);
        at += c.len_utf8();
    }
    out
}

fn skip_space(s: &[char], mut at: usize) -> usize {
    while s.get(at).is_some_and(|&c| is_space(c)) {
        at += 1;
    }
    at
}

fn word_at(s: &[char], at: usize, word: &str) -> bool {
    let mut chars = s[at.min(s.len())..].iter();
    word.chars()
        .all(|w| chars.next().is_some_and(|c| c.eq_ignore_ascii_case(&w)))
}

/// Up to 64 letters, digits or "_" at `at`; returns where they end.
fn name(s: &[char], at: usize) -> Option<usize> {
    let len = s[at.min(s.len())..]
        .iter()
        .take(64)
        .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
        .count();
    (len > 0).then_some(at + len)
}

/// The rest of a spaced-out link once "t" or "telegram" was read: a broken
/// dot, "me" or "dog", a slash and a path of one or two parts. Returns where
/// the link ends and its path.
fn spaced_tail(s: &[char], at: usize) -> Option<(usize, String)> {
    let dot = skip_space(s, at);
    let after_dot = match *s.get(dot)? {
        c if DOTS.contains(&c) => skip_space(s, dot + 1),
        open @ ('[' | '(') => {
            let inner = skip_space(s, dot + 1);
            let close = skip_space(s, inner + 1);
            let wanted = if open == '[' { ']' } else { ')' };
            if s.get(inner) != Some(&'.') || s.get(close) != Some(&wanted) {
                return None;
            }
            skip_space(s, close + 1)
        }
        // " dot ", with whitespace on both sides.
        _ if dot > at && word_at(s, dot, "dot") => {
            let after = skip_space(s, dot + 3);
            if after == dot + 3 {
                return None;
            }
            after
        }
        _ => return None,
    };
    let after_domain = if word_at(s, after_dot, "me") {
        after_dot + 2
    } else if word_at(s, after_dot, "dog") {
        after_dot + 3
    } else {
        return None;
    };
    if s.get(after_domain).is_some_and(|&c| is_word(c)) {
        return None;
    }
    let slash = skip_space(s, after_domain);
    if s.get(slash) != Some(&'/') {
        return None;
    }
    let first = skip_space(s, slash + 1);
    let plus = usize::from(s.get(first) == Some(&'+'));
    let mut end = name(s, first + plus)?;
    let mut path: String = s[first..end].iter().collect();
    // A second part, "/ name", when one follows.
    let slash = skip_space(s, end);
    if s.get(slash) == Some(&'/') {
        let second = skip_space(s, slash + 1);
        if let Some(second_end) = name(s, second) {
            path.push('/');
            path.extend(&s[second..second_end]);
            end = second_end;
        }
    }
    Some((end, path))
}

/// Telegram links broken up so the app does not make them clickable:
/// "t . me/name", "t[.]me/name", "t(.)me/name", "telegram dot me/name".
/// Returns each as a plain "https://t.me/..." URL.
pub(crate) fn spaced_links(text: &str) -> Vec<String> {
    let s: Vec<char> = text.chars().filter(|&c| !is_invisible(c)).collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < s.len() {
        let free = at == 0 || !(is_word(s[at - 1]) || s[at - 1] == '.');
        let found = if free && s[at].eq_ignore_ascii_case(&'t') {
            spaced_tail(&s, at + 1).or_else(|| {
                word_at(&s, at, "telegram")
                    .then(|| spaced_tail(&s, at + 8))
                    .flatten()
            })
        } else {
            None
        };
        match found {
            Some((end, path)) => {
                out.push(format!("https://t.me/{path}"));
                at = end;
            }
            None => at += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        let last = |s: &'static str| host(s, 0).map(|(a, b)| &s[a..b]);
        assert_eq!(last("example.com"), Some("com"));
        assert_eq!(last("a.b."), Some("b"));
        assert_eq!(last("a.b.-x"), Some("b"));
        assert_eq!(last("a."), None);
        assert_eq!(last("a.-b"), None);
        assert_eq!(last("abc"), None);
        assert_eq!(last("-a.b"), None);
        // A label holds 63 characters; a longer last label is cut there.
        let long = format!("a.{}", "b".repeat(70));
        assert_eq!(host(&long, 0), Some((2, 65)));
        let long = format!("{}.com", "b".repeat(64));
        assert_eq!(host(&long, 0), None);
    }

    #[test]
    fn trimming() {
        assert_eq!(trim("https://x.com/p)."), "https://x.com/p");
        assert_eq!(trim("https://en.wikipedia.org/wiki/Foo_(bar))"), "https://en.wikipedia.org/wiki/Foo_(bar)");
        assert_eq!(trim("x.com/[a]]"), "x.com/[a]");
        assert_eq!(trim("x.com/a»”’"), "x.com/a");
        assert_eq!(trim("...."), "");
    }
}
