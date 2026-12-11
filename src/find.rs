//! Finding links in plain text, with their positions, for any platform.
//!
//! One pass over the text. Invisible characters are set aside and
//! compatibility characters (fullwidth letters, ideographic full stops) are
//! folded first, each visible character keeping its place in the original
//! text. At every place a link may start, a scheme or a host is read ahead;
//! a failed read skips what it consumed or looked at a bounded distance, so
//! the work grows in step with the length of the text.
//!
//! The rules that keep honest text from turning into links are described in
//! the README ("What counts as a link").

use targa_finding::Confidence;
use unicode_normalization::UnicodeNormalization;

use crate::apps::Rules;
use crate::chars::{is_alnum, is_space, is_word};
use crate::parse::is_ignored;
use crate::scan::{is_invisible, trim, url_run};
use crate::tlds::is_tld;

/// How a link was written. One bit each; see `reasons` in `lib.rs`.
pub(crate) const SCHEME: u16 = 1;
pub(crate) const DEFANGED: u16 = 1 << 1;
pub(crate) const SPACED: u16 = 1 << 2;
pub(crate) const DOT_WORD: u16 = 1 << 3;
pub(crate) const DOT_LOOKALIKE: u16 = 1 << 4;
pub(crate) const FULLWIDTH: u16 = 1 << 5;
pub(crate) const INVISIBLE: u16 = 1 << 6;
pub(crate) const UNCOMMON_TLD: u16 = 1 << 7;
pub(crate) const PRODUCT_NAME: u16 = 1 << 8;
pub(crate) const MISSING_SPACE: u16 = 1 << 9;
pub(crate) const CODE_NAME: u16 = 1 << 10;
/// Any way of writing a link so that it is not one to the app showing it.
pub(crate) const DISGUISES: u16 = DEFANGED | SPACED | DOT_WORD | DOT_LOOKALIKE | FULLWIDTH | INVISIBLE;

/// A link found in a text.
#[derive(Debug)]
pub(crate) struct Hit {
    /// The link as a normal absolute URL.
    pub(crate) url: String,
    /// Where it sits in the text, in bytes.
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) confidence: Confidence,
    pub(crate) flags: u16,
}

/// Characters that stand for a dot in a broken-up link to a known host.
const LOOKALIKE_DOTS: [char; 5] = [',', '\u{b7}', '\u{2027}', '\u{2022}', '\u{2219}'];

/// "dot" in the languages it is spelled out in. Inside brackets any of
/// these counts; as a bare word only the first two do.
const DOT_WORDS: [&str; 6] = ["dot", "точка", "punto", "ponto", "punkt", "点"];
const BARE_DOT_WORDS: usize = 2;

fn closing(open: char) -> Option<char> {
    match open {
        '[' => Some(']'),
        '(' => Some(')'),
        '{' => Some('}'),
        '<' => Some('>'),
        _ => None,
    }
}

/// Most whitespace allowed on each side of a separator in a broken-up link.
const GAP: usize = 3;
/// Most separators with whitespace around them in one host.
const LOOSE: usize = 5;

const FOLDED: u8 = 1;
const AFTER_INVISIBLE: u8 = 2;

/// One visible character of the text.
#[derive(Debug, Clone, Copy)]
struct Ch {
    /// The character, folded to its plain form when it has one.
    c: char,
    /// Where it starts and ends in the text, in bytes.
    pos: usize,
    end: usize,
    flags: u8,
}

/// The plain form of a compatibility character that can stand in a host:
/// "ｅ" is "e", "。" is ".". Only single characters that fold to one ASCII
/// letter, digit or URL mark.
fn fold(c: char) -> Option<char> {
    if matches!(c, '\u{3002}' | '\u{ff0e}' | '\u{ff61}') {
        return Some('.');
    }
    let mut folded = std::iter::once(c).nfkc();
    let first = folded.next()?;
    let single = folded.next().is_none();
    let plain = first.is_ascii_alphanumeric() || "./:-_@?=&#%+[](){}".contains(first);
    (single && first != c && plain).then_some(first)
}

/// Scripts written without spaces between words (Chinese, Japanese, Korean,
/// Thai): a domain in Latin letters starts and ends where these begin.
fn is_wide(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0e00..=0x0e7f | 0x2e80..=0x9fff | 0xac00..=0xd7af | 0xf900..=0xfaff | 0x20000..=0x3ffff
    )
}

/// Where the run of link characters starting at `from` ends: at
/// whitespace, as everywhere, and also where Chinese, Japanese, Korean or
/// Thai writing or its punctuation begins, since such text follows a link
/// without a space ("加群t.me/abc进群").
fn link_run(text: &str, from: usize) -> usize {
    let stops = |c: char| is_wide(c) || matches!(u32::from(c), 0x3000..=0x303f | 0xff00..=0xffef);
    let end = url_run(text, from);
    text[from..end].find(stops).map_or(end, |n| from + n)
}

/// `url` without what follows a link in a sentence or in Markdown: closing
/// punctuation, the "](" between a Markdown link's words and its target,
/// and the "`" or "*" that close code or bold text.
fn tidy(url: &str) -> &str {
    let mut url = url.split_once("](").map_or(url, |(before, _)| before);
    loop {
        let shorter = trim(url).trim_end_matches(['`', '*']);
        if shorter.len() == url.len() {
            return url;
        }
        url = shorter;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SepKind {
    /// "."
    Dot,
    /// "[.]", "(.)", "{.}", "[dot]", "(dot)", "{dot}".
    Defang,
    /// "." with whitespace beside it.
    Spaced,
    /// " dot ".
    Word,
    /// A dot look-alike: "," or "·".
    Lookalike,
}

#[derive(Debug, Clone, Copy)]
struct Sep {
    kind: SepKind,
    /// Whitespace beside it.
    spaced: bool,
    /// Written with a compatibility character, such as "。".
    folded: bool,
}

impl Sep {
    /// Weak separators also occur between honest words, so a host built on
    /// one needs more to count as a link.
    fn weak(self) -> bool {
        matches!(self.kind, SepKind::Spaced | SepKind::Word | SepKind::Lookalike)
    }
}

/// Labels and the separators between them, as places in the stream.
#[derive(Debug)]
struct Host {
    labels: Vec<(usize, usize)>,
    seps: Vec<Sep>,
    /// The labels folded, in lower case, joined by dots.
    name: String,
    /// Where each label ends in `name`.
    ends: Vec<usize>,
}

impl Host {
    /// The host made of the first `k + 1` labels.
    fn upto(&self, k: usize) -> &str {
        &self.name[..self.ends[k]]
    }

    fn label(&self, k: usize) -> &str {
        let start = if k == 0 { 0 } else { self.ends[k - 1] + 1 };
        &self.name[start..self.ends[k]]
    }

    /// The last label of the run that starts the host and holds no weak
    /// separator: "a.b" in "a.b . c".
    fn first_group(&self) -> usize {
        self.seps.iter().position(|sep| sep.weak()).unwrap_or(self.seps.len())
    }
}

#[derive(Debug)]
struct Scheme {
    /// "https", "tg", "whatsapp", ...
    name: String,
    /// `http` or `https`: a host follows.
    web: bool,
    /// Written as `name:rest`, without "//".
    opaque: bool,
    /// Where the rest of the link starts in the stream.
    after: usize,
    flags: u16,
}

enum Step {
    Hit(Hit),
    /// Not a link; go on at this place in the stream.
    Skip(usize),
    None,
}

struct Scanner<'a> {
    text: &'a str,
    s: Vec<Ch>,
    rules: &'a Rules,
}

impl<'a> Scanner<'a> {
    fn new(text: &'a str, rules: &'a Rules) -> Self {
        let mut s = Vec::with_capacity(text.len());
        let mut hidden = false;
        for (pos, c) in text.char_indices() {
            if is_invisible(c) || is_ignored(c) {
                hidden = true;
                continue;
            }
            let end = pos + c.len_utf8();
            let (c, mut flags) = match (c.is_ascii(), fold(c)) {
                (false, Some(plain)) => (plain, FOLDED),
                _ => (c, 0),
            };
            if hidden {
                flags |= AFTER_INVISIBLE;
                hidden = false;
            }
            s.push(Ch { c, pos, end, flags });
        }
        Scanner { text, s, rules }
    }

    fn c(&self, at: usize) -> Option<char> {
        self.s.get(at).map(|ch| ch.c)
    }

    /// The place in the stream of the first character at or after `byte`.
    fn index_at(&self, byte: usize) -> usize {
        self.s.partition_point(|ch| ch.pos < byte)
    }

    /// Where the text ends for the character before `at`.
    fn end_byte(&self, at: usize) -> usize {
        at.checked_sub(1).and_then(|i| self.s.get(i)).map_or(0, |ch| ch.end)
    }

    /// May a link start at `at`? Not inside a word, an email address, a
    /// path or another link.
    fn glued(&self, at: usize) -> bool {
        let Some(prev) = at.checked_sub(1).map(|i| self.s[i]) else {
            return false;
        };
        let here = self.s[at].c;
        let in_word = || at.checked_sub(2).is_some_and(|i| is_alnum(self.s[i].c));
        match prev.c {
            // A dot that was typed as one; "。" ends a sentence.
            '.' => prev.flags & FOLDED == 0,
            '@' | '/' | '-' | '\\' | '$' => true,
            // "id_rsa.pub", "I'm.me": inside a word. "_example.com_" is not.
            '_' | '\'' | '\u{2019}' => in_word(),
            p => is_alnum(p) && is_wide(p) == is_wide(here),
        }
    }

    fn skip_space(&self, mut at: usize, most: usize) -> usize {
        let limit = at + most;
        while at < limit && self.c(at).is_some_and(is_space) {
            at += 1;
        }
        at
    }

    /// One of the first `words` spellings of "dot" at `at`, in either
    /// case. Returns where it ends.
    fn dot_word(&self, at: usize, words: usize) -> Option<usize> {
        let same = |c: char, w: char| c == w || c.to_lowercase().eq(std::iter::once(w));
        DOT_WORDS[..words].iter().find_map(|word| {
            let mut end = at;
            for w in word.chars() {
                if !self.c(end).is_some_and(|c| same(c, w)) {
                    return None;
                }
                end += 1;
            }
            Some(end)
        })
    }

    /// A domain label at `at`: a letter or digit, then up to 62 letters,
    /// digits or hyphens, all in one kind of script. Returns where it ends.
    fn label(&self, at: usize) -> Option<usize> {
        let first = self.c(at).filter(|&c| is_alnum(c))?;
        let wide = is_wide(first);
        let mut end = at + 1;
        while end - at < 63 {
            match self.c(end) {
                Some(c) if (is_alnum(c) && is_wide(c) == wide) || c == '-' => end += 1,
                _ => break,
            }
        }
        Some(end)
    }

    /// "[.]" or "[dot]" (also with round or curly brackets, and a space or
    /// two inside) at `at`. Returns where it ends.
    fn bracket_dot(&self, at: usize) -> Option<usize> {
        let close = closing(self.c(at)?)?;
        let inner = self.skip_space(at + 1, 2);
        let after = if self.c(inner) == Some('.') {
            inner + 1
        } else {
            self.dot_word(inner, DOT_WORDS.len())?
        };
        let end = self.skip_space(after, 2);
        (self.c(end) == Some(close)).then_some(end + 1)
    }

    /// A separator written tight against the label before it.
    fn tight_sep(&self, at: usize) -> Option<(usize, Sep)> {
        let ch = self.s.get(at)?;
        if ch.c == '.' {
            let sep = Sep {
                kind: SepKind::Dot,
                spaced: false,
                folded: ch.flags & FOLDED != 0,
            };
            return Some((at + 1, sep));
        }
        let sep = Sep {
            kind: SepKind::Defang,
            spaced: false,
            folded: false,
        };
        self.bracket_dot(at).map(|end| (end, sep))
    }

    /// A separator with whitespace beside it, or a dot look-alike.
    fn loose_sep(&self, at: usize) -> Option<(usize, Sep)> {
        let start = self.skip_space(at, GAP);
        let before = start > at;
        let ch = self.s.get(start)?;
        let sep = |kind, spaced| Sep {
            kind,
            spaced,
            folded: ch.flags & FOLDED != 0,
        };
        match ch.c {
            '.' => {
                let next = self.skip_space(start + 1, GAP);
                (before || next > start + 1).then(|| (next, sep(SepKind::Spaced, true)))
            }
            '[' | '(' | '{' | '<' => {
                let end = self.bracket_dot(start)?;
                let next = self.skip_space(end, GAP);
                Some((next, sep(SepKind::Defang, true)))
            }
            c if LOOKALIKE_DOTS.contains(&c) => {
                let next = self.skip_space(start + 1, GAP);
                Some((next, sep(SepKind::Lookalike, before || next > start + 1)))
            }
            _ if before => {
                let end = self.dot_word(start, BARE_DOT_WORDS)?;
                let next = self.skip_space(end, GAP);
                (next > end).then(|| (next, sep(SepKind::Word, true)))
            }
            _ => None,
        }
    }

    /// The host that starts at `at`: labels with separators between them,
    /// as far as they go. Separators with whitespace are followed at most
    /// [`LOOSE`] times.
    fn read_host(&self, at: usize) -> Option<Host> {
        let mut host = Host {
            labels: vec![(at, self.label(at)?)],
            seps: Vec::new(),
            name: String::new(),
            ends: Vec::new(),
        };
        let mut loose = 0;
        loop {
            let end = host.labels[host.labels.len() - 1].1;
            let next = |found: Option<(usize, Sep)>| {
                let (start, sep) = found?;
                Some((start, self.label(start)?, sep))
            };
            let found =
                next(self.tight_sep(end)).or_else(|| if loose < LOOSE { next(self.loose_sep(end)) } else { None });
            let Some((start, label_end, sep)) = found else {
                for (i, &(start, end)) in host.labels.iter().enumerate() {
                    if i > 0 {
                        host.name.push('.');
                    }
                    host.name
                        .extend(self.s[start..end].iter().flat_map(|ch| ch.c.to_lowercase()));
                    host.ends.push(host.name.len());
                }
                return Some(host);
            };
            if sep.spaced || sep.weak() {
                loose += 1;
            }
            host.labels.push((start, label_end));
            host.seps.push(sep);
        }
    }

    /// Do the first `k + 1` labels end in a top-level domain, or form an IP
    /// address?
    fn ends_well(&self, host: &Host, k: usize) -> bool {
        self.is_ip(host, k) || is_tld(host.label(k))
    }

    fn is_ip(&self, host: &Host, k: usize) -> bool {
        let number = |i: usize| {
            let text = host.label(i);
            text.len() <= 3 && text.bytes().all(|b| b.is_ascii_digit()) && text.parse::<u16>().is_ok_and(|n| n < 256)
        };
        k == 3 && host.seps[..3].iter().all(|sep| sep.kind == SepKind::Dot) && (0..4).all(number)
    }

    /// A path broken up with whitespace after a known host: " / name", up
    /// to four times. Returns the path and where it ends.
    fn loose_path(&self, at: usize) -> Option<(String, usize)> {
        let slash = self.skip_space(at, GAP);
        if self.c(slash) != Some('/') {
            return None;
        }
        let first = self.skip_space(slash + 1, GAP);
        if slash == at && first == slash + 1 {
            return None; // Written tight: an ordinary path.
        }
        let name = |from: usize| {
            let lead = usize::from(matches!(self.c(from), Some('+' | '~')));
            let len = self.s[(from + lead).min(self.s.len())..]
                .iter()
                .take(64)
                .take_while(|ch| ch.c.is_ascii_alphanumeric() || ch.c == '_' || ch.c == '-')
                .count();
            let end = from + lead + len;
            // "t.me/ t.me": what follows is a host of its own, not a path.
            let host = self.c(end) == Some('.') && self.c(end + 1).is_some_and(is_alnum);
            (len > 0 && !host && self.c(end) != Some('@')).then_some(end)
        };
        let mut end = name(first)?;
        let mut path: String = self.s[first..end].iter().map(|ch| ch.c).collect();
        for _ in 0..3 {
            let slash = self.skip_space(end, GAP);
            let next = self.skip_space(slash + 1, GAP);
            match name(next).filter(|_| self.c(slash) == Some('/')) {
                Some(next_end) => {
                    path.push('/');
                    path.extend(self.s[next..next_end].iter().map(|ch| ch.c));
                    end = next_end;
                }
                None => break,
            }
        }
        Some((path, end))
    }

    /// What follows a host written tight against it: a port, then a path,
    /// query or fragment up to whitespace. Returns it and where it ends in
    /// the text, in bytes.
    fn tail(&self, at: usize) -> (String, usize) {
        let host_end = self.end_byte(at);
        let mut next = at;
        if self.c(next) == Some(':') {
            let digits = self.s[next + 1..]
                .iter()
                .take(5)
                .take_while(|ch| ch.c.is_ascii_digit())
                .count();
            if digits > 0 {
                next += 1 + digits;
            }
        }
        if let Some(ch) = self.s.get(next).filter(|ch| matches!(ch.c, '/' | '?' | '#')) {
            // A path typed in fullwidth runs on through fullwidth characters.
            let run = if ch.flags & FOLDED != 0 { url_run } else { link_run };
            next = self.index_at(run(self.text, ch.pos));
        }
        if next == at {
            return (String::new(), host_end);
        }
        let from = self.s[at].pos;
        let raw = tidy(&self.text[from..self.end_byte(next)]);
        // A port or slash typed in fullwidth: use the folded characters.
        let end = self.index_at(from + raw.len());
        if self.s[at..end]
            .iter()
            .any(|ch| ch.flags & FOLDED != 0 && "/:?#".contains(ch.c))
        {
            let folded: String = self.s[at..end].iter().map(|ch| ch.c).collect();
            return (folded, from + raw.len());
        }
        (raw.to_owned(), from + raw.len())
    }

    /// Is the host made of the first `k + 1` labels a link? `scheme` is the
    /// scheme written before it, when there is one.
    fn judge(&self, host: &Host, k: usize, scheme: Option<&Scheme>) -> Option<Hit> {
        let labels = &host.labels[..=k];
        let seps = &host.seps[..k];
        let (first, last) = (labels[0], labels[k]);
        let ip = self.is_ip(host, k);
        let tld = host.label(k);
        if !ip && !is_tld(tld) {
            return None;
        }
        // The top-level domain must end the word it is in.
        if let Some(next) = self.c(last.1) {
            let same_script = is_wide(next) == is_wide(self.s[last.0].c);
            // "_example.com_": an underscore that closes italics ends it too.
            let closes = next == '_' && !self.c(last.1 + 1).is_some_and(is_word);
            if next == '@' || (is_word(next) && same_script && !closes) {
                return None;
            }
        }
        // Once a separator is weak, a plain dot after it starts something
        // else: "e.g. example.com", "join, t.me/x".
        let weak_at = seps.iter().position(|sep| sep.weak());
        if weak_at.is_some_and(|at| seps[at..].iter().any(|sep| !sep.weak())) {
            return None;
        }
        // "。" between words in Chinese or Japanese ends a sentence.
        if !tld.is_ascii() && seps.iter().any(|sep| sep.folded) {
            return None;
        }
        let name = host.upto(k);
        let letters = self.s[first.0..labels[k.saturating_sub(1)].1]
            .iter()
            .any(|ch| ch.c.is_alphabetic());
        if !ip && (k == 0 || !letters) {
            return None;
        }

        let mut flags = 0;
        for sep in seps {
            flags |= match sep.kind {
                SepKind::Dot => 0,
                SepKind::Defang => DEFANGED,
                SepKind::Spaced => SPACED,
                SepKind::Word => DOT_WORD,
                SepKind::Lookalike => DOT_LOOKALIKE,
            };
            if sep.spaced && sep.kind != SepKind::Word {
                flags |= SPACED;
            }
        }
        for (i, ch) in self.s[first.0..last.1].iter().enumerate() {
            if ch.flags & FOLDED != 0 {
                flags |= FULLWIDTH;
            }
            if i > 0 && ch.flags & AFTER_INVISIBLE != 0 {
                flags |= INVISIBLE;
            }
        }

        let known = self.rules.known_host(name);
        let loose = if known || scheme.is_some() {
            self.loose_path(last.1)
        } else {
            None
        };
        let (tail, end) = match loose {
            Some((path, end)) => {
                flags |= SPACED;
                (format!("/{path}"), self.end_byte(end))
            }
            None => self.tail(last.1),
        };
        let after = |mark: char| tail.split_once(mark).is_some_and(|(_, rest)| !rest.is_empty());
        let path = after('/');
        let www = k >= 2 && host.label(0) == "www";
        let weak = seps.iter().filter(|sep| sep.weak()).count();
        // "example.com.au": a country's domain under "com", "co", "net", ...
        let second_level = k >= 2
            && tld.chars().count() == 2
            && matches!(host.label(k - 1), "com" | "co" | "net" | "org" | "gov" | "edu" | "ac");
        let common = self.rules.common_tld(tld) || second_level;
        // Names with a digit or a hyphen ("bonus777", "cheap-pills") are
        // rarely the last word of a sentence.
        let made_up = !self.rules.word_tld(tld) && {
            let (from, to) = labels[k.saturating_sub(1)];
            let name = &self.s[from..to];
            name.iter().any(|ch| ch.c.is_alphabetic()) && name.iter().any(|ch| ch.c.is_ascii_digit() || ch.c == '-')
        };
        // "end.Start": a capital after a full stop starts a sentence.
        let raw_tld: Vec<char> = self.s[last.0..last.1].iter().map(|ch| ch.c).collect();
        let capital = raw_tld[0].is_uppercase() && raw_tld[1..].iter().any(|c| c.is_lowercase());
        // "i18n.CODES": a constant in code. A domain is typed in one case.
        let constant = raw_tld.len() > 1
            && raw_tld.iter().all(|c| c.is_uppercase())
            && self.s[first.0..labels[k.saturating_sub(1)].1]
                .iter()
                .any(|ch| ch.c.is_lowercase());
        // "miniapp.cn.{id}": a dot runs on into something that is no label.
        let runs_on = self.c(last.1) == Some('.')
            && self
                .c(last.1 + 1)
                .is_some_and(|c| !(is_space(c) || ")]}>\"'»”’".contains(c)));

        let confidence = if scheme.is_some() {
            Confidence::High
        } else if ip {
            // A bare "10.0.0.1" may be a version; "10.0.0.0/8" is a network.
            let port = tail.starts_with(':');
            let named = tail
                .split_once('/')
                .is_some_and(|(_, rest)| rest.contains(char::is_alphabetic));
            if weak > 0 || !(port || named) {
                return None;
            }
            Confidence::Medium
        } else if flags & DOT_LOOKALIKE != 0 {
            // "t,me/x": only a host on the list, written with nothing else.
            let only = seps.iter().all(|sep| sep.kind == SepKind::Lookalike);
            if !(only && path && self.rules.exact_host(name)) {
                return None;
            }
            Confidence::High
        } else if weak > 0 {
            // "the dot com bubble", "e x a m p l e dot com": not a name.
            let stopped = seps.iter().enumerate().any(|(i, sep)| {
                let word = host.label(i);
                sep.kind == SepKind::Word && (self.rules.dot_word_stop(word) || word.chars().count() == 1)
            });
            if known && path {
                Confidence::High
            } else if www || (path && common) || (weak >= 2 && common && !stopped) {
                Confidence::Medium
            } else if path {
                Confidence::Low
            } else if capital || stopped || weak > 1 {
                return None;
            } else if flags & DOT_WORD != 0 && (tld == "com" || (made_up && common)) {
                Confidence::Medium
            } else if matches!(tld, "com" | "net" | "org") || (flags & DOT_WORD != 0 && common) {
                Confidence::Low
            } else {
                return None;
            }
        } else if flags & DEFANGED != 0 && seps.iter().any(|sep| sep.spaced) && !(common || path || known || www) {
            // "a dot (.) as decimal separator": brackets set apart by spaces
            // need a top-level domain that is not also a word.
            return None;
        } else if flags & DEFANGED != 0 || (known && (path || !self.rules.code_tld(tld))) {
            // Written with brackets, or a host of an app or a shortener.
            // ("s.id" alone is more often a column in code than a link.)
            Confidence::High
        } else if www {
            Confidence::Medium
        } else if path {
            // "main.py/utils.py" names two files; "docs.rs/serde" is a link.
            if self.rules.code_tld(tld) {
                flags |= UNCOMMON_TLD;
                Confidence::Low
            } else {
                Confidence::Medium
            }
        } else {
            // "e.g.it", "9 a.m.to 5": an abbreviation run into the next word.
            let initials = k >= 2 && labels[..k].iter().all(|label| label.1 - label.0 == 1);
            if capital || constant || runs_on || initials || self.rules.code_tld(tld) {
                return None;
            }
            let receiver = host.label(0);
            if self.rules.product_name(name) {
                flags |= PRODUCT_NAME;
                Confidence::Low
            } else if self.rules.code_name(receiver)
                || (k == 1 && receiver.len() == 1 && !receiver.contains(char::is_numeric))
            {
                // "self.de", "s.co": what code calls the thing before a dot.
                flags |= CODE_NAME;
                Confidence::Low
            } else if k == 1 && self.rules.sentence_word(receiver) {
                // "ok.de rest komt later": two sentences, a space left out.
                flags |= MISSING_SPACE;
                Confidence::Low
            } else if common || made_up || after('?') {
                Confidence::Medium
            } else {
                flags |= UNCOMMON_TLD;
                Confidence::Low
            }
        };

        let (scheme_name, start) = match scheme {
            Some(scheme) => (scheme.name.as_str(), None),
            None => ("https", Some(self.s[first.0].pos)),
        };
        Some(Hit {
            url: format!("{scheme_name}://{name}{tail}"),
            // With a scheme, the caller knows where the link starts.
            start: start.unwrap_or(0),
            end,
            confidence,
            flags: flags | scheme.map_or(0, |scheme| scheme.flags | SCHEME),
        })
    }

    /// The hosts in `host` that end at a weak separator or at its end,
    /// longest first, each judged until one is a link.
    fn judge_loose(&self, host: &Host, scheme: Option<&Scheme>) -> Option<Hit> {
        let first = host.first_group();
        let last = host.labels.len() - 1;
        (first + 1..=last)
            .rev()
            .filter(|&k| k == last || host.seps[k].weak())
            .find_map(|k| self.judge(host, k, scheme))
    }

    /// A scheme at `at`: a known name, then "://" written plainly, with
    /// brackets ("[:]//", "[://]") or with whitespace (" : // "); or an
    /// app's `name:` before a letter.
    fn scheme_at(&self, at: usize) -> Option<Scheme> {
        let len = self.s[at..]
            .iter()
            .take(24)
            .take_while(|ch| ch.c.is_ascii_alphanumeric() || ch.c == '-' || ch.c == '+')
            .count();
        let word: String = self.s[at..at + len]
            .iter()
            .map(|ch| ch.c.to_ascii_lowercase())
            .collect();
        let mut flags = if self.s[at..at + len].iter().any(|ch| ch.flags & FOLDED != 0) {
            FULLWIDTH
        } else {
            0
        };
        let (name, web) = match word.as_str() {
            "http" | "https" => (word.as_str(), true),
            "hxxp" | "hxxps" => {
                flags |= DEFANGED;
                (if len == 4 { "http" } else { "https" }, true)
            }
            "tg" | "ton" => (word.as_str(), false),
            _ if self.rules.scheme(&word) || self.rules.opaque_scheme(&word) => (word.as_str(), false),
            _ => return None,
        };
        let end = at + len;
        let is = |from: usize, marks: &str| marks.chars().enumerate().all(|(i, m)| self.c(from + i) == Some(m));
        let scheme = |after: usize, opaque: bool, flags: u16| {
            Some(Scheme {
                name: name.to_owned(),
                web,
                opaque,
                after,
                flags,
            })
        };
        let slashed = web || name == "tg" || name == "ton" || self.rules.scheme(name);
        if slashed {
            if is(end, "://") {
                return scheme(end + 3, false, flags);
            }
            for marks in ["[:]//", "[://]", "(:)//", "[:]\\\\"] {
                if is(end, marks) {
                    return scheme(end + marks.chars().count(), false, flags | DEFANGED);
                }
            }
            let colon = self.skip_space(end, GAP);
            if self.c(colon) == Some(':') {
                let first = self.skip_space(colon + 1, GAP);
                let second = self.skip_space(first + 1, 2);
                let after = self.skip_space(second + 1, GAP);
                let spaces = after - end - 3;
                if self.c(first) == Some('/') && self.c(second) == Some('/') && spaces > 0 {
                    return scheme(after, false, flags | SPACED);
                }
            }
        }
        let opaque = name == "tg" || self.rules.opaque_scheme(name);
        let letter = self.c(end + 1).is_some_and(|c| c.is_ascii_alphabetic());
        if opaque && self.c(end) == Some(':') && letter {
            return scheme(end + 1, true, flags);
        }
        None
    }

    /// The authority of a link as it would be opened: bracketed dots made
    /// plain, compatibility characters folded, invisible ones dropped.
    fn authority(raw: &str) -> (String, u16) {
        let chars: Vec<char> = raw.chars().collect();
        let mut out = String::with_capacity(raw.len());
        let mut flags = 0;
        let mut i = 0;
        while let Some(&c) = chars.get(i) {
            if let Some(close) = closing(c) {
                let inside = |word: &str| {
                    let len = word.chars().count();
                    let found = chars.get(i + 1..i + 1 + len)?;
                    let same = found
                        .iter()
                        .zip(word.chars())
                        .all(|(c, w)| c.to_lowercase().eq(std::iter::once(w)));
                    (same && chars.get(i + 1 + len) == Some(&close)).then_some(len)
                };
                if let Some(len) = [".", "。", "．"].iter().chain(&DOT_WORDS).find_map(|word| inside(word)) {
                    out.push('.');
                    flags |= DEFANGED;
                    i += len + 2;
                    continue;
                }
            }
            i += 1;
            if is_invisible(c) || is_ignored(c) {
                flags |= INVISIBLE;
            } else if let Some(plain) = fold(c).filter(|_| !c.is_ascii()) {
                out.push(plain);
                flags |= FULLWIDTH;
            } else {
                out.push(c);
            }
        }
        if !out.contains('@') {
            out = out.to_lowercase();
        }
        (out, flags)
    }

    /// The link whose scheme was read at `at`.
    fn after_scheme(&self, at: usize, scheme: &Scheme) -> Option<Hit> {
        let start = self.s[at].pos;
        let from = self.s.get(scheme.after)?.pos;
        let hit = |url: String, end: usize, flags: u16| Hit {
            url,
            start,
            end,
            confidence: Confidence::High,
            flags: flags | scheme.flags | SCHEME,
        };
        if scheme.web {
            // "https://example . com": the host is broken up after the scheme.
            if let Some(host) = self.read_host(scheme.after) {
                let first = host.first_group();
                if !(first >= 1 && self.ends_well(&host, first)) {
                    if let Some(found) = self.judge_loose(&host, Some(scheme)) {
                        return Some(Hit { start, ..found });
                    }
                }
            }
        }
        // The host may be in any script; what follows it ends where
        // Chinese, Japanese, Korean or Thai writing begins.
        let whole = url_run(self.text, from);
        let host_end = match self.text[from..whole].find(['/', '?', '#']) {
            Some(n) if scheme.web => from + n,
            None if scheme.web => whole,
            _ => from,
        };
        let folded = self.s[scheme.after].flags & FOLDED != 0;
        let run = if folded {
            whole
        } else {
            link_run(self.text, host_end).min(whole)
        };
        let rest = tidy(&self.text[from..run]);
        let rest = rest.trim_end_matches(|c| is_invisible(c) || is_ignored(c));
        if rest.is_empty() {
            return None;
        }
        let end = from + rest.len();
        if !scheme.web {
            let slashes = if scheme.opaque { "" } else { "//" };
            return Some(hit(format!("{}:{slashes}{rest}", scheme.name), end, 0));
        }
        let cut = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, flags) = Scanner::authority(&rest[..cut]);
        Some(hit(
            format!("{}://{authority}{}", scheme.name, &rest[cut..]),
            end,
            flags,
        ))
    }

    /// A link without a scheme at `at`.
    fn bare(&self, at: usize) -> Step {
        let Some(host) = self.read_host(at) else {
            return Step::None;
        };
        if host.labels.len() < 2 {
            return Step::None;
        }
        let first = host.first_group();
        // "join.skype .com/x": the run before the space ends in a real
        // top-level domain too, but the longer host is the sure one.
        let loose = self.judge_loose(&host, None);
        let found = if loose.as_ref().is_some_and(|hit| hit.confidence == Confidence::High) {
            loose
        } else if first >= 1 && self.ends_well(&host, first) {
            self.judge(&host, first, None)
        } else {
            loose
        };
        match found {
            Some(hit) => Step::Hit(hit),
            None => Step::Skip(host.labels[first].1),
        }
    }

    fn link_at(&self, at: usize) -> Step {
        if let Some(scheme) = self.scheme_at(at) {
            if let Some(hit) = self.after_scheme(at, &scheme) {
                return Step::Hit(hit);
            }
        }
        self.bare(at)
    }
}

/// Every link written in `text`, in order.
pub(crate) fn scan(text: &str, rules: &Rules) -> Vec<Hit> {
    let scanner = Scanner::new(text, rules);
    let mut out = Vec::new();
    let mut at = 0;
    while at < scanner.s.len() {
        if scanner.glued(at) {
            at += 1;
            continue;
        }
        at = match scanner.link_at(at) {
            Step::Hit(hit) => {
                let next = scanner.index_at(hit.end);
                out.push(hit);
                next.max(at + 1)
            }
            Step::Skip(next) => next.max(at + 1),
            Step::None => at + 1,
        };
    }
    out
}
