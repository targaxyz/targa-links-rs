//! Which app a link leads to, and what it does there.
//!
//! The rules are data: `data/apps.json` lists, per app, the link shapes and
//! the form each one has. `data/hosts.json` lists link shorteners and the
//! top-level domains the plain-text scanner treats with more or less
//! caution. Both are embedded at compile time and read once.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::OnceLock;

use targa_finding::{Confidence, Finding, Reason, Span};

use crate::json::{self, Value};
use crate::parse::{self, Split};
use crate::Kind;

static APPS_JSON: &str = include_str!("../data/apps.json");
static HOSTS_JSON: &str = include_str!("../data/hosts.json");

/// The longest host name the domain name system allows, in bytes. Longer
/// ones are not looked up, so the work per link stays bounded.
const MAX_HOST: usize = 253;

/// What a link does in the app it leads to. See [`AppLink`].
///
/// More forms may be added, so a `match` needs a `_` arm.
///
/// ```
/// use targa_links::{app_link, Form};
///
/// assert_eq!(app_link("https://chat.whatsapp.com/AbCdEf123").form, Form::Invite);
/// assert_eq!(app_link("https://wa.me/15551234567").form, Form::Message);
/// assert_eq!(Form::Profile.as_str(), "profile");
/// assert_eq!(Form::Invite.to_string(), "invite");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[non_exhaustive]
pub enum Form {
    /// Joins a group, channel, community, server or meeting.
    Invite,
    /// Opens one person or account.
    Profile,
    /// Opens a chat to a phone number or a user.
    Message,
    /// Opens a bot or an app inside the chat app.
    Bot,
    /// Anything else: a page of the app's website, or any other website.
    Web,
}

impl Form {
    /// The form's name as it appears in labels and in `data/apps.json`:
    /// "invite", "profile", "message", "bot" or "web".
    ///
    /// ```
    /// assert_eq!(targa_links::Form::Message.as_str(), "message");
    /// ```
    pub const fn as_str(self) -> &'static str {
        match self {
            Form::Invite => "invite",
            Form::Profile => "profile",
            Form::Message => "message",
            Form::Bot => "bot",
            Form::Web => "web",
        }
    }

    fn from_name(name: &str) -> Option<Form> {
        FORMS.into_iter().find(|form| form.as_str() == name)
    }
}

impl fmt::Display for Form {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Every [`Form`].
///
/// ```
/// use targa_links::{Form, FORMS};
///
/// assert_eq!(FORMS, [Form::Invite, Form::Profile, Form::Message, Form::Bot, Form::Web]);
/// ```
pub const FORMS: [Form; 5] = [Form::Invite, Form::Profile, Form::Message, Form::Bot, Form::Web];

/// One link, with the app it leads to and what it does there.
///
/// [`app_link`] reads one URL; [`app_links`](crate::app_links) finds the
/// links in a text and fills in where each one was and how it was written.
///
/// ```
/// use targa_links::{app_link, Form};
///
/// let link = app_link("discord.gg/AbCdEf");
/// assert_eq!((link.app.as_str(), link.form), ("discord", Form::Invite));
/// assert_eq!(link.label(), "discord_invite");
/// assert_eq!(link.url, "https://discord.gg/AbCdEf");
/// assert_eq!(link.host, "discord.gg");
/// assert_eq!(link.handle_or_code.as_deref(), Some("AbCdEf"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub struct AppLink {
    /// The app the link leads to, as `data/apps.json` names it ("whatsapp",
    /// "telegram", "discord", ...), or "web" for any other website.
    pub app: String,
    /// What the link does there.
    pub form: Form,
    /// The link as a normal absolute URL.
    pub url: String,
    /// The host as a browser opens it, in lower case. For a link with an
    /// app's own scheme (`whatsapp://`, `tg://`) this is the scheme.
    pub host: String,
    /// The account, phone number, invite code or meeting number the link
    /// names, when its form has one.
    pub handle_or_code: Option<String>,
    /// For a Telegram link: its [`Kind`], as [`classify`](crate::classify)
    /// gives it.
    pub telegram: Option<Kind>,
    /// Where the link sits in the text it was found in, in bytes. `None`
    /// from [`app_link`], which reads a URL on its own.
    pub span: Option<Span>,
    /// How sure the scanner is that this is a link.
    pub confidence: Confidence,
    /// How the link was written and what stands out about it, as stable
    /// codes with a plain sentence each. See the README for the list.
    pub reasons: Vec<Reason>,
}

impl AppLink {
    /// The link's label: the app and the form joined by "_", such as
    /// "whatsapp_invite", or "web" for a link to any other website.
    ///
    /// ```
    /// use targa_links::app_link;
    ///
    /// assert_eq!(app_link("https://t.me/+AbCdEf").label(), "telegram_invite");
    /// assert_eq!(app_link("https://signal.group/#CjQKIA").label(), "signal_invite");
    /// assert_eq!(app_link("https://discord.com/channels/1/2").label(), "discord_web");
    /// assert_eq!(app_link("https://example.com").label(), "web");
    /// ```
    pub fn label(&self) -> String {
        if self.app == "web" {
            "web".to_owned()
        } else {
            format!("{}_{}", self.app, self.form)
        }
    }

    /// True when one of the reasons has this code.
    ///
    /// ```
    /// use targa_links::app_link;
    ///
    /// assert!(app_link("https://bit.ly/3xYz").has_reason("shortener"));
    /// ```
    pub fn has_reason(&self, code: &str) -> bool {
        self.reasons.iter().any(|reason| reason.code == code)
    }

    /// The link as a [`Finding`], the result type the Targa tools share:
    /// kind `link`, the label of [`AppLink::label`], the URL as the value.
    ///
    /// ```
    /// use targa_links::{app_link, Confidence, FindingKind};
    ///
    /// let finding = app_link("https://wa.me/15551234567").to_finding();
    /// assert_eq!(finding.kind, FindingKind::Link);
    /// assert_eq!(finding.label, "whatsapp_message");
    /// assert_eq!(finding.value, "https://wa.me/15551234567");
    /// assert_eq!(finding.confidence, Confidence::High);
    /// ```
    pub fn to_finding(&self) -> Finding {
        Finding {
            kind: targa_finding::Kind::Link,
            label: self.label(),
            value: self.url.clone(),
            span: self.span,
            field: None,
            confidence: self.confidence,
            reasons: self.reasons.clone(),
        }
    }
}

impl From<AppLink> for Finding {
    fn from(link: AppLink) -> Finding {
        let label = link.label();
        Finding {
            kind: targa_finding::Kind::Link,
            label,
            value: link.url,
            span: link.span,
            field: None,
            confidence: link.confidence,
            reasons: link.reasons,
        }
    }
}

/// One part of a path or fragment in a rule.
#[derive(Debug)]
enum Seg {
    /// These letters, in either case.
    Literal(String),
    /// `{handle}` or `{code}`: one part, kept.
    Capture,
    /// `*`: any one part.
    Any,
    /// `**`: whatever is left, also nothing.
    Rest,
}

#[derive(Debug)]
enum QueryRule {
    /// `?{handle}`: the whole query, kept.
    Whole,
    /// `?key` (must be there) or `?key={handle}` (kept).
    Key { key: String, capture: bool },
}

#[derive(Debug)]
struct Rule {
    app: usize,
    form: Form,
    /// `*.host`: also matches every subdomain.
    wild: bool,
    path: Vec<Seg>,
    query: Vec<QueryRule>,
    fragment: Option<Vec<Seg>>,
    not: Vec<String>,
}

enum Target {
    Host(String),
    Scheme { name: String, opaque: bool },
}

fn segments(text: &str) -> Option<Vec<Seg>> {
    let segs: Vec<Seg> = text
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| match part {
            "**" => Seg::Rest,
            "*" => Seg::Any,
            _ if part.starts_with('{') && part.ends_with('}') => Seg::Capture,
            _ => Seg::Literal(part.to_ascii_lowercase()),
        })
        .collect();
    let rests = segs.iter().filter(|seg| matches!(seg, Seg::Rest)).count();
    let last_is_rest = matches!(segs.last(), Some(Seg::Rest));
    (rests == 0 || (rests == 1 && last_is_rest)).then_some(segs)
}

fn is_scheme(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-'))
}

/// One `match` pattern of `data/apps.json` (the README describes the format).
fn compile(pattern: &str, app: usize, form: Form, not: Vec<String>) -> Option<(Target, Rule)> {
    let (pattern, fragment) = match pattern.split_once('#') {
        Some((pattern, fragment)) => (pattern, Some(segments(fragment)?)),
        None => (pattern, None),
    };
    let (pattern, query) = pattern.split_once('?').unwrap_or((pattern, ""));
    let mut query_rules = Vec::new();
    for part in query.split('&').filter(|part| !part.is_empty()) {
        let capture = |value: &str| value.starts_with('{') && value.ends_with('}');
        query_rules.push(match part.split_once('=') {
            None if capture(part) => QueryRule::Whole,
            None => QueryRule::Key {
                key: part.to_ascii_lowercase(),
                capture: false,
            },
            Some((key, value)) if capture(value) => QueryRule::Key {
                key: key.to_ascii_lowercase(),
                capture: true,
            },
            Some(_) => return None,
        });
    }
    let (target, wild, path) = if let Some((scheme, rest)) = pattern.split_once("://") {
        let name = scheme.to_ascii_lowercase();
        (Target::Scheme { name, opaque: false }, false, rest)
    } else if let Some((scheme, rest)) = pattern.split_once(':').filter(|(scheme, _)| is_scheme(scheme)) {
        let name = scheme.to_ascii_lowercase();
        (Target::Scheme { name, opaque: true }, false, rest)
    } else {
        let (host, path) = match pattern.find('/') {
            Some(slash) => pattern.split_at(slash),
            None => (pattern, ""),
        };
        let (host, wild) = match host.strip_prefix("*.") {
            Some(host) => (host, true),
            None => (host, false),
        };
        if host.is_empty() || host.contains(['*', '{', ':']) {
            return None;
        }
        (Target::Host(host.to_ascii_lowercase()), wild, path)
    };
    let rule = Rule {
        app,
        form,
        wild,
        path: segments(path)?,
        query: query_rules,
        fragment,
        not,
    };
    Some((target, rule))
}

/// Do `parts` fit `rule`? Returns what the last `{...}` held.
fn fit(rule: &[Seg], parts: &[&str], last_takes_rest: bool) -> Option<Option<String>> {
    let mut kept = None;
    for (i, seg) in rule.iter().enumerate() {
        if matches!(seg, Seg::Rest) {
            return Some(kept);
        }
        let part = *parts.get(i)?;
        match seg {
            Seg::Literal(word) if part.eq_ignore_ascii_case(word) => {}
            Seg::Literal(_) => return None,
            Seg::Capture if last_takes_rest && i + 1 == rule.len() => {
                return Some(Some(parts[i..].join("/")));
            }
            Seg::Capture => kept = Some(part.to_owned()),
            Seg::Any | Seg::Rest => {}
        }
    }
    (parts.len() == rule.len()).then_some(kept)
}

impl Rule {
    /// Does the URL fit? Returns the handle or code it names.
    fn matches(&self, path: &[&str], query: Option<&str>, fragment: Option<&str>) -> Option<Option<String>> {
        let mut kept = fit(&self.path, path, false)?;
        for rule in &self.query {
            let query = query.filter(|query| !query.is_empty())?;
            match rule {
                QueryRule::Whole => kept = Some(query.to_owned()),
                QueryRule::Key { key, capture } => {
                    let value = query.split('&').find_map(|pair| {
                        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                        name.eq_ignore_ascii_case(key).then_some(value)
                    })?;
                    if *capture {
                        if value.is_empty() {
                            return None;
                        }
                        kept = Some(value.to_owned());
                    }
                }
            }
        }
        if let Some(rule) = &self.fragment {
            let parts: Vec<&str> = fragment?.split('/').filter(|part| !part.is_empty()).collect();
            if let Some(found) = fit(rule, &parts, true)? {
                kept = Some(found);
            }
        }
        if let Some(found) = &kept {
            if self.not.contains(&found.to_lowercase()) {
                return None;
            }
        }
        Some(kept)
    }
}

/// The data files, read once.
#[derive(Debug, Default)]
pub(crate) struct Rules {
    /// Each app's name in labels ("whatsapp").
    apps: Vec<String>,
    by_host: HashMap<String, Vec<Rule>>,
    by_scheme: HashMap<String, Vec<Rule>>,
    /// App schemes written with "//" (`whatsapp://`).
    schemes: HashSet<String>,
    /// App schemes written without (`skype:name`).
    opaque: HashSet<String>,
    /// Hosts of apps and shorteners: a link to one is surely a link.
    known: HashSet<String>,
    shorteners: HashSet<String>,
    common_tlds: HashSet<String>,
    word_tlds: HashSet<String>,
    code_tlds: HashSet<String>,
    sentence_words: HashSet<String>,
    code_names: HashSet<String>,
    product_names: HashSet<String>,
    dot_word_stoplist: HashSet<String>,
}

fn set(value: &Value, key: &str) -> HashSet<String> {
    value.strings(key).into_iter().map(str::to_lowercase).collect()
}

impl Rules {
    /// The rules in the two data files, or `None` when a file is malformed.
    fn load(apps_json: &str, hosts_json: &str) -> Option<Rules> {
        let mut rules = Rules::default();
        let apps = json::parse(apps_json)?;
        for entry in apps.get("apps")?.items() {
            let name = entry.get("app")?.as_str()?;
            let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
            if name.is_empty() || name == "web" || !name.bytes().all(plain) {
                return None;
            }
            let app = rules.apps.len();
            rules.apps.push(name.to_owned());
            // An app read by code (Telegram) only names its hosts and schemes.
            rules.known.extend(set(entry, "hosts"));
            for link in entry.get("links").map_or(&[][..], Value::items) {
                let form = Form::from_name(link.get("form")?.as_str()?)?;
                let pattern = link.get("match")?.as_str()?;
                let not = link.strings("not").into_iter().map(str::to_lowercase).collect();
                let (target, rule) = compile(pattern, app, form, not)?;
                match target {
                    Target::Host(host) => {
                        rules.known.insert(host.clone());
                        rules.by_host.entry(host).or_default().push(rule);
                    }
                    Target::Scheme { name, opaque } => {
                        let names = if opaque { &mut rules.opaque } else { &mut rules.schemes };
                        names.insert(name.clone());
                        rules.by_scheme.entry(name).or_default().push(rule);
                    }
                }
            }
        }
        let hosts = json::parse(hosts_json)?;
        rules.shorteners = set(&hosts, "shorteners");
        rules.known.extend(rules.shorteners.iter().cloned());
        rules.common_tlds = set(&hosts, "common_tlds");
        rules.word_tlds = set(&hosts, "word_tlds");
        rules.code_tlds = set(&hosts, "code_tlds");
        rules.sentence_words = set(&hosts, "sentence_words");
        rules.code_names = set(&hosts, "code_names");
        rules.product_names = set(&hosts, "product_names");
        rules.dot_word_stoplist = set(&hosts, "dot_word_stoplist");
        Some(rules)
    }

    /// The embedded rules. A test checks that the embedded files load.
    pub(crate) fn get() -> &'static Rules {
        static RULES: OnceLock<Rules> = OnceLock::new();
        RULES.get_or_init(|| Rules::load(APPS_JSON, HOSTS_JSON).unwrap_or_default())
    }

    /// Is `host` (lower case), or a domain above it, in `names`?
    fn within(names: &HashSet<String>, host: &str) -> bool {
        if host.len() > MAX_HOST {
            return false;
        }
        let mut rest = host;
        loop {
            if names.contains(rest) {
                return true;
            }
            match rest.split_once('.') {
                Some((_, parent)) => rest = parent,
                None => return false,
            }
        }
    }

    /// Does `host` belong to an app or a link shortener?
    pub(crate) fn known_host(&self, host: &str) -> bool {
        Rules::within(&self.known, host)
    }

    pub(crate) fn shortener(&self, host: &str) -> bool {
        self.shorteners.contains(host.strip_prefix("www.").unwrap_or(host))
    }

    /// Is `name` (lower case) an app's scheme written with "//"?
    pub(crate) fn scheme(&self, name: &str) -> bool {
        self.schemes.contains(name)
    }

    /// Is `name` (lower case) an app's scheme written as `name:rest`?
    pub(crate) fn opaque_scheme(&self, name: &str) -> bool {
        self.opaque.contains(name)
    }

    pub(crate) fn common_tld(&self, tld: &str) -> bool {
        self.common_tlds.contains(tld)
    }

    /// Is `host` exactly a host of an app or a link shortener?
    pub(crate) fn exact_host(&self, host: &str) -> bool {
        self.known.contains(host)
    }

    pub(crate) fn word_tld(&self, tld: &str) -> bool {
        self.word_tlds.contains(tld)
    }

    pub(crate) fn sentence_word(&self, word: &str) -> bool {
        self.sentence_words.contains(word)
    }

    /// Is `name` what code calls the thing before a dot ("self", "this")?
    pub(crate) fn code_name(&self, name: &str) -> bool {
        self.code_names.contains(name)
    }

    pub(crate) fn code_tld(&self, tld: &str) -> bool {
        self.code_tlds.contains(tld)
    }

    pub(crate) fn product_name(&self, host: &str) -> bool {
        self.product_names.contains(host)
    }

    pub(crate) fn dot_word_stop(&self, word: &str) -> bool {
        self.dot_word_stoplist.contains(word)
    }

    /// The app, form and handle of a link that is not Telegram's.
    fn read(&self, url: &Split) -> Option<(&str, Form, Option<String>)> {
        let query = url.query.as_deref();
        let fragment = url.fragment.as_deref();
        let hit = |rule: &Rule, kept| (self.apps[rule.app].as_str(), rule.form, kept);
        if !url.web {
            // "whatsapp://send?phone=1" and "skype:name": the parts after the scheme.
            let parts: Vec<&str> = [url.authority.as_str()]
                .into_iter()
                .chain(url.path.split('/'))
                .filter(|part| !part.is_empty())
                .collect();
            let rules = self.by_scheme.get(&url.scheme)?;
            return rules
                .iter()
                .find_map(|rule| rule.matches(&parts, query, fragment).map(|kept| hit(rule, kept)));
        }
        let host = url.host.strip_prefix("www.").unwrap_or(&url.host);
        if host.len() > MAX_HOST {
            return None;
        }
        let parts: Vec<&str> = url.path.split('/').filter(|part| !part.is_empty()).collect();
        let mut domain = host;
        loop {
            for rule in self.by_host.get(domain).map_or(&[][..], Vec::as_slice) {
                if domain.len() == host.len() || rule.wild {
                    if let Some(kept) = rule.matches(&parts, query, fragment) {
                        return Some(hit(rule, kept));
                    }
                }
            }
            domain = domain.split_once('.')?.1;
        }
    }
}

/// The apps whose links are labelled, as their names appear in labels.
///
/// ```
/// let apps = targa_links::apps();
/// assert!(apps.contains(&"whatsapp") && apps.contains(&"telegram") && apps.contains(&"discord"));
/// ```
pub fn apps() -> Vec<&'static str> {
    Rules::get().apps.iter().map(String::as_str).collect()
}

fn form_of(kind: Kind) -> Form {
    match kind {
        Kind::Invite | Kind::Folder => Form::Invite,
        Kind::Bot | Kind::MiniApp => Form::Bot,
        Kind::Username | Kind::User => Form::Profile,
        Kind::Phone => Form::Message,
        _ => Form::Web,
    }
}

fn is_ip(host: &str) -> bool {
    let number = |part: &str| {
        let hex = part
            .strip_prefix("0x")
            .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_hexdigit()));
        hex || (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    };
    host.starts_with('[') || (!host.is_empty() && host.split('.').all(number))
}

pub(crate) fn reason(code: &str, detail: &str) -> Reason {
    Reason {
        code: code.to_owned(),
        detail: detail.to_owned(),
    }
}

/// What `url` leads to: the app, what the link does there, and the account
/// or code it names.
///
/// A URL without a scheme is read as `https://`. Telegram links are read by
/// [`classify`](crate::classify) and keep their [`Kind`] in
/// [`AppLink::telegram`]; every other app is read by the rules in
/// `data/apps.json`. A link no rule knows is app "web", form [`Form::Web`].
/// The reasons name what stands out about the URL itself: `shortener`,
/// `punycode_host`, `ip_host`, `credentials_in_url`.
///
/// ```
/// use targa_links::{app_link, Form, Kind};
///
/// let link = app_link("https://api.whatsapp.com/send?phone=15551234567&text=hi");
/// assert_eq!((link.label().as_str(), link.handle_or_code.as_deref()), ("whatsapp_message", Some("15551234567")));
///
/// let link = app_link("t.me/+AbCdEf");
/// assert_eq!((link.app.as_str(), link.form, link.telegram), ("telegram", Form::Invite, Some(Kind::Invite)));
///
/// assert_eq!(app_link("https://signal.me/#p/+15551234567").label(), "signal_message");
/// assert_eq!(app_link("viber://pa?chatURI=shopbot").label(), "viber_bot");
/// assert_eq!(app_link("https://www.instagram.com/some.user/").label(), "instagram_profile");
/// assert_eq!(app_link("https://www.instagram.com/p/Cabc/").label(), "instagram_web");
///
/// let link = app_link("http://user:pw@192.168.0.1/login");
/// assert_eq!(link.label(), "web");
/// assert!(link.has_reason("ip_host") && link.has_reason("credentials_in_url"));
/// ```
pub fn app_link(url: &str) -> AppLink {
    let rules = Rules::get();
    let url = parse::absolute(url);
    let target = parse::classify(&url);
    let split = parse::split(&url);
    let mut link = AppLink {
        app: "web".to_owned(),
        form: Form::Web,
        host: target.host.clone(),
        handle_or_code: None,
        telegram: None,
        span: None,
        confidence: Confidence::High,
        reasons: Vec::new(),
        url,
    };
    if target.kind != Kind::Web {
        link.app = "telegram".to_owned();
        link.form = form_of(target.kind);
        link.telegram = Some(target.kind);
        link.handle_or_code = match target.kind {
            Kind::Invite | Kind::Folder | Kind::Phone => target.param,
            _ => target.username,
        };
    } else if let Some(split) = &split {
        if let Some((app, form, kept)) = rules.read(split) {
            link.app = app.to_owned();
            link.form = form;
            link.handle_or_code = kept;
        }
        if !split.web {
            link.host = split.scheme.clone();
        }
    }
    if let Some(split) = split.filter(|split| split.web) {
        if split.authority.contains('@') {
            link.reasons.push(reason(
                "credentials_in_url",
                "The link has a user name before the host, which can hide where it really leads.",
            ));
        }
        if is_ip(&split.host) {
            link.reasons.push(reason(
                "ip_host",
                "The link leads to a numeric address instead of a domain name.",
            ));
        }
        if split.host.split('.').any(|label| label.starts_with("xn--")) {
            link.reasons.push(reason(
                "punycode_host",
                "The host is an encoded international name (punycode), which can imitate another name.",
            ));
        }
        if rules.shortener(&split.host) {
            link.reasons.push(reason(
                "shortener",
                "The link goes through a link shortener, so its destination is not visible.",
            ));
        }
    }
    link
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_data_loads() {
        let rules = Rules::load(APPS_JSON, HOSTS_JSON).expect("data files load");
        assert!(rules.apps.len() >= 12);
        assert!(rules.known_host("t.me") && rules.known_host("sub.wa.me") && rules.known_host("bit.ly"));
        assert!(!rules.known_host("example.com") && !rules.known_host("notwa.me"));
        assert!(rules.scheme("whatsapp") && rules.opaque_scheme("skype") && !rules.scheme("https"));
        // Every list of top-level domains holds real ones only.
        for tld in rules.common_tlds.iter().chain(&rules.code_tlds).chain(&rules.word_tlds) {
            assert!(crate::tlds::is_tld(tld), "{tld}");
        }
        assert!(rules.common_tlds.is_disjoint(&rules.code_tlds));
        assert!(rules.common_tlds.is_disjoint(&rules.word_tlds));
        assert!(rules.code_tlds.is_disjoint(&rules.word_tlds));
        assert!(rules.sentence_word("ok") && rules.dot_word_stop("polka"));
    }

    #[test]
    fn malformed_data_is_refused_not_trusted() {
        let hosts = "{}";
        let bad = [
            "",
            "{}",
            r#"{"apps": [{"app": "web", "links": []}]}"#,
            r#"{"apps": [{"app": "Upper", "links": []}]}"#,
            r#"{"apps": [{"app": "x", "links": [{"form": "nope", "match": "x.com/{code}"}]}]}"#,
            r#"{"apps": [{"app": "x", "links": [{"form": "web", "match": "x.com/**/more"}]}]}"#,
            r#"{"apps": [{"app": "x", "links": [{"form": "web", "match": "x.com?key=fixed"}]}]}"#,
            r#"{"apps": [{"app": "x", "links": [{"form": "web"}]}]}"#,
        ];
        for apps in bad {
            assert!(Rules::load(apps, hosts).is_none(), "{apps}");
        }
        assert!(Rules::load(r#"{"apps": []}"#, hosts).is_some());
    }

    #[test]
    fn patterns() {
        let label = |url: &str| app_link(url).label();
        let kept = |url: &str| app_link(url).handle_or_code;
        assert_eq!(label("https://chat.whatsapp.com/"), "whatsapp_web");
        assert_eq!(label("https://WWW.WhatsApp.com/channel/0029Va"), "whatsapp_invite");
        assert_eq!(label("https://faq.whatsapp.com/123"), "whatsapp_web");
        assert_eq!(label("https://notwhatsapp.com/channel/x"), "web");
        assert_eq!(label("https://us02web.zoom.us/j/81234567890?pwd=abc"), "zoom_invite");
        assert_eq!(kept("https://zoom.us/j/81234567890"), Some("81234567890".into()));
        assert_eq!(label("https://instagram.com/explore/tags/x"), "instagram_web");
        assert_eq!(label("https://instagram.com/Reel/abc"), "instagram_web");
        assert_eq!(label("skype:live:some_user?chat"), "skype_message");
        assert_eq!(kept("skype:echo123?call"), Some("echo123".into()));
        assert_eq!(label("sgnl://signal.group/#CjQKIAbc"), "signal_invite");
        assert_eq!(label("https://signal.me/"), "signal_web");
        assert_eq!(kept("weixin://dl/chat?some_id"), Some("some_id".into()));
        assert_eq!(
            kept("https://join.slack.com/t/team/shared_invite/zt-abc"),
            Some("zt-abc".into())
        );
        assert_eq!(label("https://invite.viber.com/?g2=AQBabc"), "viber_invite");
        assert_eq!(label("https://meet.google.com/new"), "meet_web");
        assert_eq!(label("https://meet.google.com/abc-defg-hij"), "meet_invite");
        assert_eq!(label("https://wa.me/"), "whatsapp_web");
        assert_eq!(app_link("whatsapp://send?phone=1").host, "whatsapp");
        assert_eq!(app_link("https://xn--80ak6aa92e.com").reasons[0].code, "punycode_host");
        assert_eq!(app_link("http://3232235777/x").reasons[0].code, "ip_host");
        assert_eq!(app_link("http://[::1]/x").reasons[0].code, "ip_host");
    }
}
