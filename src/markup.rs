//! Links in Markdown and HTML, where the words shown and the link they lead
//! to are written side by side: `[words](url)` and `<a href="url">words</a>`.
//!
//! Both readers look ahead a bounded distance from each place a link may
//! start, so the work grows in step with the length of the text.

/// A link with its own words, found in marked-up text.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Marked {
    /// Where the whole construct sits in the text, in bytes.
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// The words shown, when there are any.
    pub(crate) label: Option<String>,
    /// Where the link leads, as written.
    pub(crate) target: String,
}

/// Longest link target, title and HTML tag read, in bytes.
const TARGET: usize = 2048;
const TITLE: usize = 512;
/// Longest run of words between `<a>` and `</a>` read, in bytes.
const WORDS: usize = 4096;

fn skip_blank(bytes: &[u8], mut at: usize) -> usize {
    let limit = at + 16;
    while at < limit && matches!(bytes.get(at), Some(b' ' | b'\t')) {
        at += 1;
    }
    at
}

/// The target of a Markdown link whose "(" is just before `at`. Returns the
/// target's range and the place after the closing ")".
fn markdown_target(bytes: &[u8], at: usize) -> Option<(usize, usize, usize)> {
    let start = skip_blank(bytes, at);
    let limit = (start + TARGET).min(bytes.len());
    let (from, to, mut next) = if bytes.get(start) == Some(&b'<') {
        let close = (start + 1..limit).find(|&i| matches!(bytes[i], b'>' | b'\n'))?;
        (start + 1, close, close + 1)
    } else {
        // Up to whitespace or the ")" that closes the link; "(" and ")"
        // inside the target pair up.
        let mut depth = 0usize;
        let mut end = start;
        while end < limit {
            match bytes[end] {
                b'(' => depth += 1,
                b')' if depth == 0 => break,
                b')' => depth -= 1,
                b' ' | b'\t' | b'\n' | b'\r' => break,
                _ => {}
            }
            end += 1;
        }
        (start, end, end)
    };
    next = skip_blank(bytes, next);
    if let Some(&quote @ (b'"' | b'\'')) = bytes.get(next) {
        let limit = (next + 1 + TITLE).min(bytes.len());
        let close = (next + 1..limit).find(|&i| bytes[i] == quote || bytes[i] == b'\n')?;
        next = skip_blank(bytes, close + 1);
    }
    (bytes.get(next) == Some(&b')') && to > from).then_some((from, to, next + 1))
}

/// `[words](target)` and `![words](target)` in `text`, in order.
pub(crate) fn markdown(text: &str) -> Vec<Marked> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut open = None;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            b'[' => open = Some(at),
            b']' => {
                if let (Some(start), Some(b'(')) = (open.take(), bytes.get(at + 1)) {
                    if let Some((from, to, end)) = markdown_target(bytes, at + 2) {
                        let image = start > 0 && bytes[start - 1] == b'!';
                        out.push(Marked {
                            start: start - usize::from(image),
                            end,
                            label: Some(text[start + 1..at].to_owned()),
                            target: text[from..to].to_owned(),
                        });
                        at = end;
                        continue;
                    }
                }
            }
            _ => {}
        }
        at += 1;
    }
    out
}

/// `text` with the character references HTML allows in an attribute or in
/// words read out: `&amp;`, `&#46;`, `&#x2e;` and the common names.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        let decoded = end.and_then(|end| {
            let name = &rest[1..end];
            let code = match name.strip_prefix('#') {
                Some(number) => match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => number.parse().ok(),
                },
                None => match name {
                    "amp" => Some(0x26),
                    "lt" => Some(0x3c),
                    "gt" => Some(0x3e),
                    "quot" => Some(0x22),
                    "apos" => Some(0x27),
                    "nbsp" => Some(0xa0),
                    "period" => Some(0x2e),
                    "sol" => Some(0x2f),
                    "colon" => Some(0x3a),
                    _ => None,
                },
            };
            Some((char::from_u32(code?)?, end + 1))
        });
        match decoded {
            Some((c, used)) => {
                out.push(c);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The value of the `href` attribute among `attributes`.
fn href(attributes: &str) -> Option<&str> {
    let bytes = attributes.as_bytes();
    let blank = |b: u8| b.is_ascii_whitespace() || b == b'/';
    let mut at = 0;
    while at < bytes.len() {
        while bytes.get(at).is_some_and(|&b| blank(b)) {
            at += 1;
        }
        let name_start = at;
        while bytes.get(at).is_some_and(|&b| !blank(b) && b != b'=') {
            at += 1;
        }
        let name = &attributes[name_start..at];
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        if bytes.get(at) != Some(&b'=') {
            if at == name_start {
                at += 1;
            }
            continue;
        }
        at += 1;
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        let (from, to) = match bytes.get(at) {
            Some(&quote @ (b'"' | b'\'')) => {
                let close = bytes[at + 1..].iter().position(|&b| b == quote);
                let to = close.map_or(bytes.len(), |n| at + 1 + n);
                (at + 1, to)
            }
            _ => {
                let len = bytes[at..].iter().position(u8::is_ascii_whitespace);
                (at, len.map_or(bytes.len(), |n| at + n))
            }
        };
        at = to + 1;
        if name.eq_ignore_ascii_case("href") {
            return Some(&attributes[from..to]);
        }
    }
    None
}

/// Where the tag opened at `at` ends: its ">" outside quotes.
fn tag_end(bytes: &[u8], at: usize) -> Option<usize> {
    let limit = (at + TARGET).min(bytes.len());
    let mut quote = None;
    for (i, &b) in bytes.iter().enumerate().take(limit).skip(at) {
        match (quote, b) {
            (None, b'>') => return Some(i),
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), _) if q == b => quote = None,
            _ => {}
        }
    }
    None
}

/// The words in a piece of HTML: tags dropped, character references read.
fn words(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    unescape(&out)
}

/// `<a href="target">words</a>` in `text`, in order.
pub(crate) fn html(text: &str) -> Vec<Marked> {
    let bytes = text.as_bytes();
    let is_at = |at: usize, word: &[u8]| {
        bytes
            .get(at..at + word.len())
            .is_some_and(|found| found.eq_ignore_ascii_case(word))
    };
    // Every "</a", so the end of a link's words is found without rereading.
    let closes: Vec<usize> = (0..bytes.len())
        .filter(|&i| bytes[i] == b'<' && is_at(i, b"</a"))
        .collect();
    let mut out = Vec::new();
    // The next ">" at or after `at`; it only moves forward.
    let mut gt = 0;
    let mut at = 0;
    while at < bytes.len() {
        let opens = bytes[at] == b'<' && is_at(at, b"<a") && bytes.get(at + 2).is_some_and(u8::is_ascii_whitespace);
        if !opens {
            at += 1;
            continue;
        }
        gt = gt.max(at);
        while gt < bytes.len() && bytes[gt] != b'>' {
            gt += 1;
        }
        let end = if gt < at + TARGET { tag_end(bytes, at) } else { None };
        let Some(tag_close) = end else {
            at += 1;
            continue;
        };
        let target = href(&text[at + 2..tag_close]).map(|value| unescape(value.trim()));
        let Some(target) = target.filter(|target| !target.is_empty()) else {
            at = tag_close + 1;
            continue;
        };
        let close = closes.get(closes.partition_point(|&i| i <= tag_close)).copied();
        let (label, end) = match close.filter(|&close| close - tag_close <= WORDS) {
            Some(close) => {
                let after = (close + 3..(close + 19).min(bytes.len())).find(|&i| bytes[i] == b'>');
                (
                    Some(words(&text[tag_close + 1..close])),
                    after.map_or(close + 3, |i| i + 1),
                )
            }
            None => (None, tag_close + 1),
        };
        out.push(Marked {
            start: at,
            end,
            label,
            target,
        });
        at = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(found: &[Marked]) -> Vec<(Option<&str>, &str)> {
        found.iter().map(|m| (m.label.as_deref(), m.target.as_str())).collect()
    }

    #[test]
    fn markdown_links() {
        let text = "a [one](https://a.example) b ![pic](b.example/x.png \"title\") [w](<c.example/a b>) \
                    [f](https://en.wikipedia.org/wiki/A_(b)) [no] (x) [no]() \\[esc](d.example) [open](never";
        assert_eq!(
            pairs(&markdown(text)),
            [
                (Some("one"), "https://a.example"),
                (Some("pic"), "b.example/x.png"),
                (Some("w"), "c.example/a b"),
                (Some("f"), "https://en.wikipedia.org/wiki/A_(b)"),
            ]
        );
        let found = markdown("é [é](x.com) é");
        assert_eq!((found[0].start, found[0].end), (3, 14));
        assert_eq!(markdown("![i](x.com)")[0].start, 0);
    }

    #[test]
    fn html_links() {
        let text = "<p><a href=\"https://a.example/?x=1&amp;y=2\">go <b>here</b></a> \
                    <A class=x HREF='b.example'>B</A > <a href=c.example>c</a> <a name=x>no</a> \
                    <abbr href=\"no\">x</abbr> <a href=\"d.example\" title=\"a > b\">d &amp; e</a> <a href=\"e.example\">open";
        assert_eq!(
            pairs(&html(text)),
            [
                (Some("go here"), "https://a.example/?x=1&y=2"),
                (Some("B"), "b.example"),
                (Some("c"), "c.example"),
                (Some("d & e"), "d.example"),
                (None, "e.example"),
            ]
        );
        assert_eq!(
            unescape("&#104;&#x74;tp&colon;&sol;&sol;x&period;com &bogus; &#xZZ; &"),
            "http://x.com &bogus; &#xZZ; &"
        );
    }
}
