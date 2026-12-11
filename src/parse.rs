//! Reading one URL: its host as a browser opens it, and what it points to.

use std::borrow::Cow;

use unicode_normalization::UnicodeNormalization;

use crate::chars::{is_digits, is_space, is_username};
use crate::Kind;

const TELEGRAM_HOSTS: [&str; 3] = ["t.me", "telegram.me", "telegram.dog"];

/// Paths on t.me that are not usernames; also never taken as `<name>.t.me`.
const RESERVED: [&str; 30] = [
    "addemoji",
    "addlist",
    "addstickers",
    "addstyle",
    "addtheme",
    "auction",
    "auth",
    "boost",
    "call",
    "confirmphone",
    "contact",
    "giftcode",
    "invoice",
    "joinchat",
    "login",
    "m",
    "nft",
    "proxy",
    "setlanguage",
    "share",
    "socks",
    "web",
    "a",
    "k",
    "z",
    "c",
    "s",
    "iv",
    "bg",
    "www",
];

/// Schemes browsers parse as "special" (WHATWG URL): "\\" counts as "/", and
/// any run of slashes after "scheme:" leads to the host ("https:t.me/x").
const SPECIAL: [&str; 5] = ["http", "https", "ws", "wss", "ftp"];

/// What a URL was read as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) kind: Kind,
    pub(crate) host: String,
    pub(crate) username: Option<String>,
    pub(crate) param: Option<String>,
}

impl Target {
    fn new(kind: Kind, host: impl Into<String>) -> Self {
        Target {
            kind,
            host: host.into(),
            username: None,
            param: None,
        }
    }

    fn username(mut self, username: &str) -> Self {
        self.username = Some(username.to_owned());
        self
    }

    fn param(mut self, param: Option<&str>) -> Self {
        self.param = param.map(str::to_owned);
        self
    }
}

/// `scheme:[//authority]path[?query]`, the fragment dropped, nothing decoded.
struct Parts<'a> {
    scheme: &'a str,
    authority: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
}

fn parts(url: &str) -> Option<Parts<'_>> {
    let bytes = url.as_bytes();
    if !bytes.first()?.is_ascii_alphabetic() {
        return None;
    }
    let colon = bytes
        .iter()
        .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-')))?;
    if bytes[colon] != b':' {
        return None;
    }
    let scheme = &url[..colon];
    let mut rest = &url[colon + 1..];
    let mut authority = None;
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        authority = Some(&after[..end]);
        rest = &after[end..];
    }
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let path = &rest[..end];
    let query = rest[end..].strip_prefix('?').map(|q| q.split('#').next().unwrap_or(""));
    Some(Parts {
        scheme,
        authority,
        path,
        query,
    })
}

/// `url` as a browser reads it before parsing: no C0 controls or spaces at
/// either end, no tab or newline anywhere.
fn clean(url: &str) -> Cow<'_, str> {
    let url = url.trim_matches(|c: char| c <= ' ');
    if url.contains(['\t', '\n', '\r']) {
        Cow::Owned(url.replace(['\t', '\n', '\r'], ""))
    } else {
        Cow::Borrowed(url)
    }
}

/// `url` as a browser reads it when its scheme is special: backslashes before
/// the query are slashes, and "https:t.me" or "https:/t.me" mean "https://t.me".
fn special(url: &str) -> String {
    let (scheme, rest) = url.split_once(':').unwrap_or((url, ""));
    let cut = rest.find(['?', '#']).unwrap_or(rest.len());
    let head = rest[..cut].replace('\\', "/");
    format!("{scheme}://{}{}", head.trim_start_matches('/'), &rest[cut..])
}

/// Code points host parsing drops (UTS #46 "ignored" after NFKC, as WHATWG
/// URL parsers apply it): soft hyphen, zero width space, word joiner,
/// variation selectors, Hangul fillers and the like. "t\u{ad}.me" opens t.me.
pub(crate) fn is_ignored(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'
            | '\u{2060}'..='\u{2064}'
            | '\u{206a}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0100}'..='\u{e01ef}'
    )
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

/// Each run of `%XX` in `s` decoded as UTF-8, bad bytes becoming U+FFFD.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut run = Vec::new();
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        let byte = match bytes[i..] {
            [b'%', hi, lo, ..] => hex(hi).zip(hex(lo)).map(|(hi, lo)| hi << 4 | lo),
            _ => None,
        };
        match byte {
            Some(byte) => {
                if run.is_empty() {
                    out.push_str(&s[copied..i]);
                }
                run.push(byte);
                i += 3;
                copied = i;
            }
            None => {
                if !run.is_empty() {
                    out.push_str(&String::from_utf8_lossy(&run));
                    run.clear();
                }
                i += 1;
            }
        }
    }
    out.push_str(&String::from_utf8_lossy(&run));
    out.push_str(&s[copied..]);
    out
}

/// The host of `authority` as a browser opens it: no user or port,
/// percent-decoded, fullwidth letters and dots folded (NFKC, UTS #46 dots),
/// ignored code points such as a soft hyphen dropped.
pub(crate) fn host_of(authority: &str) -> String {
    let host = authority.rsplit('@').next().unwrap_or("");
    let no_digits = host.trim_end_matches(|c: char| c.is_ascii_digit());
    let host = no_digits.strip_suffix(':').unwrap_or(host);
    let mut host = if host.contains('%') {
        Cow::Owned(percent_decode(host))
    } else {
        Cow::Borrowed(host)
    };
    if !host.is_ascii() {
        let folded = host
            .nfkc()
            .map(|c| match c {
                '\u{3002}' | '\u{ff0e}' | '\u{ff61}' => '.',
                c => c,
            })
            .filter(|&c| !is_ignored(c))
            .collect();
        host = Cow::Owned(folded);
    }
    host.to_lowercase().trim_end_matches('.').to_owned()
}

/// A query string: keys in lower case, the first value of a repeated key wins.
struct Query<'a>(Vec<(String, &'a str)>);

impl<'a> Query<'a> {
    fn new(q: Option<&'a str>) -> Self {
        let pairs = q.unwrap_or("").split('&').filter(|pair| !pair.is_empty());
        Query(
            pairs
                .map(|pair| {
                    let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
                    (key.to_lowercase(), value)
                })
                .collect(),
        )
    }

    fn get(&self, key: &str) -> Option<&'a str> {
        self.0.iter().find(|(k, _)| k == key).map(|&(_, v)| v)
    }

    fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// The value of `key` when it is there and not empty.
    fn filled(&self, key: &str) -> Option<&'a str> {
        self.get(key).filter(|v| !v.is_empty())
    }
}

/// Is `host` Telegram's, and the username of a `<username>.t.me` host.
fn telegram_host(host: &str) -> Option<Option<&str>> {
    let host = host.strip_prefix("www.").unwrap_or(host);
    if TELEGRAM_HOSTS.contains(&host) {
        return Some(None);
    }
    TELEGRAM_HOSTS.iter().find_map(|base| {
        let sub = host.strip_suffix(base)?.strip_suffix('.')?;
        (is_username(sub) && !RESERVED.contains(&sub)).then_some(Some(sub))
    })
}

fn username_kind<'a>(username: &str, rest: Option<&str>, q: &Query<'a>) -> (Kind, Option<&'a str>) {
    if let Some(next) = rest {
        if is_digits(next) || next == "s" {
            return (Kind::Message, None);
        }
        return (Kind::MiniApp, q.get("startapp")); // t.me/<bot>/<app>
    }
    if q.has("startapp") {
        return (Kind::MiniApp, q.get("startapp"));
    }
    for key in ["start", "startgroup", "startchannel"] {
        if q.has(key) {
            return (Kind::Bot, q.filled(key));
        }
    }
    if q.has("admin") || q.has("ref") {
        return (Kind::Bot, None);
    }
    let tail = &username.as_bytes()[username.len().saturating_sub(3)..];
    if tail.eq_ignore_ascii_case(b"bot") {
        return (Kind::Bot, None);
    }
    (Kind::Username, None)
}

/// What `url` points to. `url` must carry a scheme (see [`absolute`]);
/// without one it reads as a website with no host.
pub(crate) fn classify(url: &str) -> Target {
    let url = clean(url);
    let Some(first) = parts(&url) else {
        return Target::new(Kind::Web, "");
    };
    let scheme = first.scheme.to_ascii_lowercase();
    let rewritten;
    let p = if SPECIAL.contains(&scheme.as_str()) {
        rewritten = special(&url);
        match parts(&rewritten) {
            Some(p) => p,
            None => return Target::new(Kind::Web, ""),
        }
    } else {
        first
    };
    let mut host = host_of(p.authority.unwrap_or(""));
    let mut path = p.path;
    if scheme == "tg" && p.authority.unwrap_or("").is_empty() && !path.is_empty() && !path.contains('/') {
        host = path.to_lowercase(); // tg:resolve?domain=...
        path = "";
    }
    let q = Query::new(p.query);
    if scheme == "tg" {
        return classify_tg(&host, &q);
    }
    if !matches!(scheme.as_str(), "http" | "https" | "ton") || host.is_empty() {
        return Target::new(Kind::Web, host);
    }
    let Some(sub) = telegram_host(&host) else {
        return Target::new(Kind::Web, host);
    };
    let mut seg = sub.into_iter().chain(path.split('/').filter(|s| !s.is_empty()));
    let host = "t.me";
    let Some(first) = seg.next() else {
        return Target::new(Kind::Telegram, host);
    };
    let second = seg.next();
    if let Some(rest) = first.strip_prefix('+') {
        if is_digits(rest) {
            return Target::new(Kind::Phone, host).param(Some(rest));
        }
        return Target::new(Kind::Invite, host).param(Some(rest).filter(|r| !r.is_empty()));
    }
    let low = first.to_lowercase();
    match low.as_str() {
        "joinchat" => return Target::new(Kind::Invite, host).param(second),
        "addlist" => return Target::new(Kind::Folder, host).param(second),
        "proxy" | "socks" => return Target::new(Kind::Proxy, host),
        "c" => return Target::new(Kind::Message, host),
        "s" => {
            if let Some(name) = second.filter(|s| is_username(s)) {
                return Target::new(Kind::Username, host).username(name);
            }
        }
        _ => {}
    }
    if RESERVED.contains(&low.as_str()) || first.starts_with('$') || !is_username(first) {
        return Target::new(Kind::Telegram, host);
    }
    let (kind, param) = username_kind(first, second, &q);
    Target::new(kind, host).username(first).param(param)
}

fn classify_tg(action: &str, q: &Query<'_>) -> Target {
    let host = "tg";
    match action {
        "resolve" => {
            if let Some(phone) = q.get("phone") {
                return Target::new(Kind::Phone, host).param(Some(phone));
            }
            let Some(name) = q.get("domain").filter(|name| is_username(name)) else {
                return Target::new(Kind::Telegram, host);
            };
            if q.has("post") || q.has("story") {
                return Target::new(Kind::Message, host).username(name);
            }
            let (kind, param) = username_kind(name, q.filled("appname"), q);
            Target::new(kind, host).username(name).param(param)
        }
        "join" => Target::new(Kind::Invite, host).param(q.filled("invite")),
        "addlist" => Target::new(Kind::Folder, host).param(q.filled("slug")),
        "proxy" | "socks" => Target::new(Kind::Proxy, host),
        "privatepost" => Target::new(Kind::Message, host),
        "user" | "openmessage" => Target::new(Kind::User, host),
        _ => Target::new(Kind::Telegram, host),
    }
}

/// `url` without surrounding whitespace, and with "https://" in front when
/// it has no scheme.
pub(crate) fn absolute(url: &str) -> String {
    let url = url.trim_matches(is_space);
    if parts(&clean(url)).is_some() {
        url.to_owned()
    } else {
        format!("https://{url}")
    }
}

/// A URL in the parts the app rules match on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Split {
    /// The scheme in lower case.
    pub(crate) scheme: String,
    /// True for `http` and `https`.
    pub(crate) web: bool,
    /// What stands between "//" and the path, as written.
    pub(crate) authority: String,
    /// The host as a browser opens it (see [`host_of`]).
    pub(crate) host: String,
    pub(crate) path: String,
    pub(crate) query: Option<String>,
    pub(crate) fragment: Option<String>,
}

/// `url` split into its parts, read as a browser reads it. `url` must carry
/// a scheme (see [`absolute`]).
pub(crate) fn split(url: &str) -> Option<Split> {
    let url = clean(url);
    let scheme = parts(&url)?.scheme.to_ascii_lowercase();
    let rewritten;
    let text: &str = if SPECIAL.contains(&scheme.as_str()) {
        rewritten = special(&url);
        &rewritten
    } else {
        &url
    };
    let (text, fragment) = match text.split_once('#') {
        Some((text, fragment)) => (text, Some(fragment.to_owned())),
        None => (text, None),
    };
    let p = parts(text)?;
    let authority = p.authority.unwrap_or("");
    Some(Split {
        web: matches!(scheme.as_str(), "http" | "https"),
        scheme,
        authority: authority.to_owned(),
        host: host_of(authority),
        path: p.path.to_owned(),
        query: p.query.map(str::to_owned),
        fragment,
    })
}
