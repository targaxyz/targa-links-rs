//! Finds every link in a message on any platform, including hidden and
//! disguised ones, and says which app it leads to.
//!
//! Spam, scams and abuse rarely show their link plainly. It is written as
//! "hxxp://example[.]com" or "wa . me/1555…" so the app does not make it
//! clickable and a link filter does not see it, set in fullwidth letters,
//! split by invisible characters, or put behind innocent words. This crate
//! finds them all, gives each one back as a normal URL with its place in
//! the text, and says whether it is a WhatsApp invite, a Telegram bot, a
//! Discord server, a Signal chat or a plain website.
//!
//! For any chat app, dating app, job board or marketplace:
//!
//! - [`findings`] and [`findings_with`] read plain text and return one
//!   [`Finding`] per link: label, URL, span, confidence and reasons.
//! - [`app_links`] and [`app_links_with`] return the same links as
//!   [`AppLink`]s, with the app, the [`Form`] and the handle or code as
//!   separate fields. [`app_link`] reads one URL.
//! - [`findings_markdown`] and [`findings_html`] also read the links behind
//!   words; [`is_deceptive`] says whether the words shown read as a
//!   different link than the one they lead to.
//! - [`FindOptions`] holds the allow list for the platform's own hosts and
//!   the switches.
//!
//! ```
//! use targa_links::{findings, Confidence};
//!
//! let text = "new group 👉 chat[.]whatsapp[.]com/AbC123, or t . me/+XyZ789";
//! let found = findings(text);
//! assert_eq!(found[0].label, "whatsapp_invite");
//! assert_eq!(found[0].value, "https://chat.whatsapp.com/AbC123");
//! assert_eq!(found[0].span.unwrap().slice(text), Some("chat[.]whatsapp[.]com/AbC123"));
//! assert!(found[0].has_reason("defanged"));
//! assert_eq!(found[1].label, "telegram_invite");
//! assert_eq!(found[1].value, "https://t.me/+XyZ789");
//! assert_eq!(found[1].confidence, Confidence::High);
//! ```
//!
//! For Telegram, in depth:
//!
//! - [`extract`] reads a whole [`Message`]: the text or caption, its
//!   entities, spaced-out links and the inline keyboard.
//! - [`find_links`] reads plain text.
//! - [`classify`] says what one URL points to: an invite, a bot, a mini app,
//!   a username, a website and so on ([`Kind`]).
//! - [`add_to_group_link`] builds the link that adds your own bot to a group
//!   with the admin rights it needs.
//!
//! ```
//! use targa_links::{extract, InlineKeyboardButton, Kind, Message, MessageEntity, Options, Source};
//!
//! let message = Message {
//!     text: Some("Free gift: t . me/+Secret, details here".into()),
//!     entities: vec![MessageEntity::text_link(27, 7, "https://evil.example")],
//!     reply_markup: Some(vec![vec![InlineKeyboardButton::url("Claim", "https://t.me/claim_demo_bot?start=x")]].into()),
//!     ..Message::default()
//! };
//!
//! let links = extract(&message, Options::default());
//! let found: Vec<_> = links.iter().map(|link| (link.source, link.kind, link.url.as_str())).collect();
//! assert_eq!(
//!     found,
//!     [
//!         (Source::Spaced, Kind::Invite, "https://t.me/+Secret"),
//!         (Source::Hidden, Kind::Web, "https://evil.example"),
//!         (Source::Button, Kind::Bot, "https://t.me/claim_demo_bot?start=x"),
//!     ]
//! );
//! ```
//!
//! # Features
//!
//! - `serde` (off by default): `Deserialize` for [`Message`] and its parts,
//!   so the JSON of a Bot API message reads directly, and `Serialize` and
//!   `Deserialize` for [`Link`], [`Kind`], [`Source`], [`AppLink`], [`Form`]
//!   and [`Finding`].
//!
//! # Guarantees
//!
//! No `unsafe` code. No function panics, whatever the input: entity offsets
//! outside the text or inside an emoji are handled. The time taken grows in
//! step with the length of the input; nothing backtracks.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod apps;
mod chars;
mod find;
mod json;
mod markup;
mod message;
mod parse;
mod scan;
mod tlds;

use std::collections::HashSet;
use std::fmt;

pub use apps::{app_link, apps, AppLink, Form, FORMS};
pub use message::{InlineKeyboardButton, InlineKeyboardMarkup, LoginUrl, Message, MessageEntity, User, WebAppInfo};
/// The result type the Targa tools share, re-exported whole.
pub use targa_finding;
/// [`targa_finding::Kind`]: what a [`Finding`] is in broad terms. Every
/// finding of this crate is a `Link`. Renamed here because [`Kind`] is what
/// a Telegram link points to.
pub use targa_finding::Kind as FindingKind;
pub use targa_finding::{Confidence, Finding, Reason, Span};

/// What a link points to. See [`classify`].
///
/// More kinds may be added as other chat apps' link formats are covered, so
/// a `match` needs a `_` arm.
///
/// ```
/// use targa_links::{classify, Kind};
///
/// assert_eq!(classify("t.me/addlist/abc"), Kind::Folder);
/// assert_eq!(Kind::MiniApp.as_str(), "mini_app");
/// assert_eq!(Kind::Invite.to_string(), "invite");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[non_exhaustive]
pub enum Kind {
    /// A private group or channel invite (`t.me/+AbC…`, `t.me/joinchat/…`).
    Invite,
    /// A chat folder that adds several chats at once (`t.me/addlist/…`).
    Folder,
    /// A bot, from a start parameter (`?start=`, `?startgroup`) or a
    /// username ending in "bot", which Telegram requires of bot usernames.
    Bot,
    /// A mini app (`?startapp`, `t.me/<bot>/<app>`, a web app button).
    MiniApp,
    /// A public user, group or channel (`t.me/name`).
    Username,
    /// A user by numeric id (`tg://user?id=…`).
    User,
    /// A message or story (`t.me/name/123`, `t.me/c/…`).
    Message,
    /// A phone number link (`t.me/+12025550123`).
    Phone,
    /// A proxy server setting (`t.me/proxy?…`, `t.me/socks?…`).
    Proxy,
    /// Any other Telegram link (stickers, themes, boosts, ...).
    Telegram,
    /// Everything else.
    Web,
}

impl Kind {
    /// The kind's name as the Python and JavaScript ports spell it:
    /// "invite", "folder", "bot", "mini_app", "username", "user", "message",
    /// "phone", "proxy", "telegram" or "web".
    ///
    /// ```
    /// use targa_links::Kind;
    ///
    /// assert_eq!(Kind::Username.as_str(), "username");
    /// ```
    pub const fn as_str(self) -> &'static str {
        match self {
            Kind::Invite => "invite",
            Kind::Folder => "folder",
            Kind::Bot => "bot",
            Kind::MiniApp => "mini_app",
            Kind::Username => "username",
            Kind::User => "user",
            Kind::Message => "message",
            Kind::Phone => "phone",
            Kind::Proxy => "proxy",
            Kind::Telegram => "telegram",
            Kind::Web => "web",
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Every [`Kind`], in the order the Python and JavaScript ports list them.
///
/// ```
/// use targa_links::{Kind, KINDS};
///
/// assert_eq!(KINDS.len(), 11);
/// assert_eq!(KINDS[0], Kind::Invite);
/// ```
pub const KINDS: [Kind; 11] = [
    Kind::Invite,
    Kind::Folder,
    Kind::Bot,
    Kind::MiniApp,
    Kind::Username,
    Kind::User,
    Kind::Message,
    Kind::Phone,
    Kind::Proxy,
    Kind::Telegram,
    Kind::Web,
];

/// Where a link was found. [`extract`] groups its links in this order.
///
/// ```
/// use targa_links::{find_links, Options, Source};
///
/// let links = find_links("t[.]me/scam_demo_bot", Options::default());
/// assert_eq!(links[0].source, Source::Spaced);
/// assert_eq!(Source::Spaced.as_str(), "spaced");
/// assert!(Source::Text < Source::Button);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum Source {
    /// A link shown in the text.
    Text,
    /// A Telegram link broken up so it is not clickable ("t . me/name").
    Spaced,
    /// A link behind other words (a `text_link` entity).
    Hidden,
    /// An @username, or a mention of a user without one.
    Mention,
    /// An inline button: a URL, login or web app button.
    Button,
}

impl Source {
    /// The source's name as the Python and JavaScript ports spell it:
    /// "text", "spaced", "hidden", "mention" or "button".
    ///
    /// ```
    /// use targa_links::Source;
    ///
    /// assert_eq!(Source::Hidden.as_str(), "hidden");
    /// ```
    pub const fn as_str(self) -> &'static str {
        match self {
            Source::Text => "text",
            Source::Spaced => "spaced",
            Source::Hidden => "hidden",
            Source::Mention => "mention",
            Source::Button => "button",
        }
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Every [`Source`], in the order [`extract`] groups links.
///
/// ```
/// use targa_links::{Source, SOURCES};
///
/// assert_eq!(SOURCES, [Source::Text, Source::Spaced, Source::Hidden, Source::Mention, Source::Button]);
/// ```
pub const SOURCES: [Source; 5] = [
    Source::Text,
    Source::Spaced,
    Source::Hidden,
    Source::Mention,
    Source::Button,
];

/// Admin rights an add-to-group link can ask for, as Telegram names them.
/// See [`add_to_group_link`].
///
/// ```
/// use targa_links::ADMIN_RIGHTS;
///
/// assert_eq!(ADMIN_RIGHTS.len(), 17);
/// assert!(ADMIN_RIGHTS.contains(&"delete_messages"));
/// ```
pub const ADMIN_RIGHTS: [&str; 17] = [
    "change_info",
    "post_messages",
    "edit_messages",
    "delete_messages",
    "restrict_members",
    "invite_users",
    "pin_messages",
    "manage_topics",
    "promote_members",
    "manage_video_chats",
    "anonymous",
    "manage_chat",
    "post_stories",
    "edit_stories",
    "delete_stories",
    "manage_direct_messages",
    "manage_tags",
];

/// One link found in a message.
///
/// ```
/// use targa_links::{extract, Kind, Message, MessageEntity, Options, Source};
///
/// // The words say "telegram.org"; the link goes somewhere else.
/// let message = Message {
///     text: Some("Log in at telegram.org".into()),
///     entities: vec![MessageEntity::text_link(10, 12, "https://telegrarn.org/login")],
///     ..Message::default()
/// };
/// let links = extract(&message, Options::default());
/// let link = &links[0];
/// assert_eq!(link.url, "https://telegrarn.org/login");
/// assert_eq!((link.kind, link.source), (Kind::Web, Source::Hidden));
/// assert_eq!(link.host, "telegrarn.org");
/// assert_eq!(link.label.as_deref(), Some("telegram.org"));
/// assert!(link.deceptive);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Link {
    /// The link as it would be opened ("https://" added when the text left
    /// it out).
    pub url: String,
    /// What the link points to.
    pub kind: Kind,
    /// Where the link was found.
    pub source: Source,
    /// The host as a browser opens it, in lower case: "t.me" for every
    /// Telegram web link, "tg" for `tg:` links.
    pub host: String,
    /// For a Telegram link: the account it names.
    pub username: Option<String>,
    /// For a Telegram link: the invite hash, folder slug, phone number or
    /// start parameter.
    pub param: Option<String>,
    /// The text shown instead of the link, for hidden links, mentions of a
    /// user without a username, and buttons.
    pub label: Option<String>,
    /// True when the label itself reads as a different link, such as the
    /// words "telegram.org" leading to another site.
    pub deceptive: bool,
}

/// How [`extract`] and [`find_links`] read a message.
///
/// ```
/// use targa_links::{find_links, Options};
///
/// assert_eq!(find_links("DM @durov", Options::default()).len(), 1);
/// assert!(find_links("DM @durov", Options { mentions: false }).is_empty());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Options {
    /// Report @mentions as links (`true` by default).
    pub mentions: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { mentions: true }
    }
}

/// What [`add_to_group_link`] puts in the link besides the bot.
///
/// ```
/// use targa_links::{add_to_group_link, GroupLinkOptions};
///
/// let options = GroupLinkOptions { rights: &["post_messages"], channel: true, ..Default::default() };
/// assert_eq!(
///     add_to_group_link("my_bot", &options).unwrap(),
///     "https://t.me/my_bot?startchannel&admin=post_messages"
/// );
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct GroupLinkOptions<'a> {
    /// Admin rights to ask for, names from [`ADMIN_RIGHTS`]. Telegram asks
    /// the person adding the bot to grant them. A right named twice counts once.
    pub rights: &'a [&'a str],
    /// A start parameter (1 to 64 letters, digits, "_" or "-") that Telegram
    /// passes to the bot once it is added, so you can tell which page or
    /// campaign the add came from. Not allowed for a channel.
    pub source: Option<&'a str>,
    /// Build a link that adds the bot to a channel instead of a group. A
    /// channel link needs at least one right.
    pub channel: bool,
}

/// Why [`add_to_group_link`] could not build a link.
///
/// ```
/// use targa_links::{add_to_group_link, Error, GroupLinkOptions};
///
/// let options = GroupLinkOptions { rights: &["ban_users"], ..Default::default() };
/// let error = add_to_group_link("my_bot", &options).unwrap_err();
/// assert_eq!(error, Error::UnknownRights(vec!["ban_users".into()]));
/// assert_eq!(error.to_string(), "unknown admin rights: ban_users");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The bot's name is not a Telegram username: a letter, then 3 to 31
    /// letters, digits or "_". Holds the name as given.
    BadUsername(String),
    /// These rights are not in [`ADMIN_RIGHTS`].
    UnknownRights(Vec<String>),
    /// The source is not 1 to 64 letters, digits, "_" or "-".
    BadSource,
    /// A channel link was given a source, which Telegram does not allow.
    ChannelSource,
    /// A channel link was given no admin right; Telegram requires one.
    ChannelNeedsRight,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BadUsername(bot) => write!(f, "not a bot username: {bot:?}"),
            Error::UnknownRights(rights) => write!(f, "unknown admin rights: {}", rights.join(", ")),
            Error::BadSource => f.write_str("source must be 1 to 64 letters, digits, '_' or '-'"),
            Error::ChannelSource => f.write_str("a channel link takes no source parameter"),
            Error::ChannelNeedsRight => f.write_str("a channel link needs at least one admin right"),
        }
    }
}

impl std::error::Error for Error {}

/// What `url` points to.
///
/// Covers `t.me`, `telegram.me`, `telegram.dog`, `<name>.t.me` and `tg:`
/// links; anything else is [`Kind::Web`]. A URL without a scheme is read as
/// `https://`. The host is read as a browser reads it, so `https://t%2Eme/+x`
/// and `https://ｔ.ｍｅ/+x` are invites too, and `https://evil.example\@t.me/x`
/// is not a Telegram link.
///
/// ```
/// use targa_links::{classify, Kind};
///
/// assert_eq!(classify("t.me/+AbCdEf123"), Kind::Invite);
/// assert_eq!(classify("t.me/addlist/abc"), Kind::Folder);
/// assert_eq!(classify("t.me/some_bot?start=ref1"), Kind::Bot);
/// assert_eq!(classify("t.me/wallet/start?startapp=x"), Kind::MiniApp);
/// assert_eq!(classify("tg://resolve?domain=durov"), Kind::Username);
/// assert_eq!(classify("tg://user?id=42"), Kind::User);
/// assert_eq!(classify("t.me/durov/123"), Kind::Message);
/// assert_eq!(classify("t.me/+12025550123"), Kind::Phone);
/// assert_eq!(classify("t.me/proxy?server=1.2.3.4&port=443"), Kind::Proxy);
/// assert_eq!(classify("t.me/addstickers/pack"), Kind::Telegram);
/// assert_eq!(classify("https://example.com/t.me/durov"), Kind::Web);
/// ```
pub fn classify(url: &str) -> Kind {
    parse::classify(&parse::absolute(url)).kind
}

/// A link to `url`, which already has its scheme.
fn link(url: String, source: Source, label: Option<String>) -> Link {
    let target = parse::classify(&url);
    link_to(url, target, source, label)
}

/// Do the words of `label` read as a link, and as none that leads to `target`?
fn deceptive(label: &str, target: &parse::Target) -> bool {
    fn key<'a>(host: &'a str, username: &Option<String>) -> (&'a str, String) {
        let username = username.as_deref().unwrap_or("").to_ascii_lowercase();
        (host.strip_prefix("www.").unwrap_or(host), username)
    }
    let shown = scan::visible_links(label);
    let wanted = key(&target.host, &target.username);
    !shown.is_empty() && shown.iter().all(|(_, t)| key(&t.host, &t.username) != wanted)
}

fn link_to(url: String, target: parse::Target, source: Source, label: Option<String>) -> Link {
    // Deceptive: the label shows links, and none of them is this one.
    let deceptive = label.as_deref().is_some_and(|label| deceptive(label, &target));
    Link {
        url,
        kind: target.kind,
        source,
        host: target.host,
        username: target.username,
        param: target.param,
        label,
        deceptive,
    }
}

/// Do the words shown for a link read as a different link than the one they
/// lead to?
///
/// For any platform that gives link text and target separately (Markdown,
/// HTML, rich text). True when `label_text` itself shows one or more links
/// and none of them has the host of `url` (and, for Telegram links, the
/// account). Words that show no link are never deceptive. This is the check
/// behind [`Link::deceptive`].
///
/// ```
/// use targa_links::is_deceptive;
///
/// assert!(is_deceptive("paypal.com", "https://paypa1.example/login"));
/// assert!(is_deceptive("Log in at https://bank.example", "http://203.0.113.7/"));
/// assert!(is_deceptive("t.me/durov", "https://t.me/durov_support"));
/// assert!(!is_deceptive("www.example.com/help", "https://example.com/"));
/// assert!(!is_deceptive("click here", "https://anything.example"));
/// ```
pub fn is_deceptive(label_text: &str, url: &str) -> bool {
    deceptive(label_text, &parse::classify(&parse::absolute(url)))
}

/// Links written in plain `text`: shown links, spaced-out Telegram links and
/// @mentions.
///
/// Use [`extract`] for a whole message: it also reads hidden links and
/// buttons. A bare domain counts only when it ends in a real top-level
/// domain, so "file.txt" is not a link but "example.com" is. Each link
/// appears once per source: shown links first, then spaced-out ones, then
/// mentions.
///
/// ```
/// use targa_links::{find_links, Kind, Options, Source};
///
/// let links = find_links("Visit example.com/a, then t.me/durov (or https://x.com/p).", Options::default());
/// let urls: Vec<_> = links.iter().map(|link| link.url.as_str()).collect();
/// assert_eq!(urls, ["https://example.com/a", "https://t.me/durov", "https://x.com/p"]);
///
/// let links = find_links("join t . me/+AbCdEf", Options::default());
/// assert_eq!((links[0].source, links[0].kind), (Source::Spaced, Kind::Invite));
/// assert_eq!(links[0].param.as_deref(), Some("AbCdEf"));
///
/// assert!(find_links("file.txt v1.2.3 a@example.com", Options::default()).is_empty());
/// ```
pub fn find_links(text: &str, options: Options) -> Vec<Link> {
    let mut found: Vec<Link> = Vec::new();
    let mut seen: HashSet<(String, Source)> = HashSet::new();
    let mut add = |link: Link| {
        let hidden_by_text = link.source == Source::Spaced && seen.contains(&(link.url.clone(), Source::Text));
        if !hidden_by_text && seen.insert((link.url.clone(), link.source)) {
            found.push(link);
        }
    };
    for (url, target) in scan::visible_links(text) {
        add(link_to(url, target, Source::Text, None));
    }
    for url in scan::spaced_links(text) {
        add(link(url, Source::Spaced, None));
    }
    if options.mentions {
        for name in scan::mentions(text) {
            add(link(format!("https://t.me/{name}"), Source::Mention, None));
        }
    }
    found
}

/// `text` with the words of hidden links blanked out, so a label that reads
/// like a link ("telegram.org" leading elsewhere) is not reported as shown.
fn mask_labels(text: &str, entities: &[(&MessageEntity, String)]) -> Option<String> {
    let labels = || {
        let hides = |kind: &str| kind == "text_link" || kind == "text_mention";
        entities.iter().filter(move |(_, kind)| hides(kind)).map(|(e, _)| e)
    };
    labels().next()?;
    let units = text.encode_utf16().count();
    // The number of labels covering UTF-16 unit i changes by depth[i] there.
    let mut depth = vec![0i32; units + 1];
    for e in labels() {
        let end = e.offset.saturating_add(e.length).min(units);
        if e.offset < end {
            depth[e.offset] += 1;
            depth[end] -= 1;
        }
    }
    let mut covered = 0;
    let mut unit = 0;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        covered += depth[unit];
        out.push(if covered > 0 { ' ' } else { c });
        if c.len_utf16() == 2 {
            covered += depth[unit + 1];
        }
        unit += c.len_utf16();
    }
    Some(out)
}

fn entity_links(text: &str, entities: &[(&MessageEntity, String)], found: &mut Vec<Link>) {
    // Bot API offsets count UTF-16 code units.
    let units: Vec<u16> = text.encode_utf16().collect();
    let shown = |e: &MessageEntity| {
        let start = e.offset.min(units.len());
        let end = e.offset.saturating_add(e.length).min(units.len());
        String::from_utf16_lossy(&units[start..end])
    };
    for (e, kind) in entities {
        match kind.as_str() {
            "url" => found.push(link(parse::absolute(&shown(e)), Source::Text, None)),
            "text_link" => {
                if let Some(url) = e.url.as_deref().filter(|url| !url.is_empty()) {
                    found.push(link(url.to_owned(), Source::Hidden, Some(shown(e))));
                }
            }
            "mention" => {
                if let Some(name) = shown(e).strip_prefix('@') {
                    found.push(link(format!("https://t.me/{name}"), Source::Mention, None));
                }
            }
            "text_mention" => {
                if let Some(user) = e.user {
                    found.push(link(
                        format!("tg://user?id={}", user.id),
                        Source::Mention,
                        Some(shown(e)),
                    ));
                }
            }
            _ => {}
        }
    }
}

fn button_links(markup: &InlineKeyboardMarkup, found: &mut Vec<Link>) {
    for button in markup.inline_keyboard.iter().flatten() {
        let label = || button.text.clone();
        let filled = |url: &str| !url.is_empty();
        if let Some(url) = button.url.as_deref().filter(|u| filled(u)) {
            found.push(link(url.to_owned(), Source::Button, label()));
        }
        if let Some(login) = button.login_url.as_ref().filter(|l| filled(&l.url)) {
            found.push(link(login.url.clone(), Source::Button, label()));
        }
        if let Some(app) = button.web_app.as_ref().filter(|a| filled(&a.url)) {
            let mut link = link(app.url.clone(), Source::Button, label());
            link.kind = Kind::MiniApp;
            found.push(link);
        }
    }
}

/// Every link in a Telegram message, each with its kind and where it was found.
///
/// Reads the text and the caption, their entities (links shown, links hidden
/// behind words, mentions), spaced-out Telegram links and the inline
/// keyboard (URL, login and web app buttons). Each link appears once per
/// source, grouped in the order of [`SOURCES`]. Set
/// [`mentions`](Options::mentions) to `false` to leave @mentions out.
///
/// ```
/// use targa_links::{extract, InlineKeyboardButton, Kind, Message, MessageEntity, Options, Source};
///
/// let text = "Free gift t . me/+Secret, details here, write @gift_demo_bot or visit example.org";
/// let message = Message {
///     text: Some(text.into()),
///     entities: vec![
///         MessageEntity::text_link(26, 7, "https://evil.example/p"),
///         MessageEntity::new("mention", 46, 14),
///         MessageEntity::new("url", 70, 11),
///     ],
///     reply_markup: Some(vec![vec![InlineKeyboardButton::web_app("Open", "https://app.example")]].into()),
///     ..Message::default()
/// };
///
/// let links = extract(&message, Options::default());
/// let found: Vec<_> = links.iter().map(|link| (link.source, link.kind, link.url.as_str())).collect();
/// assert_eq!(
///     found,
///     [
///         (Source::Text, Kind::Web, "https://example.org"),
///         (Source::Spaced, Kind::Invite, "https://t.me/+Secret"),
///         (Source::Hidden, Kind::Web, "https://evil.example/p"),
///         (Source::Mention, Kind::Bot, "https://t.me/gift_demo_bot"),
///         (Source::Button, Kind::MiniApp, "https://app.example"),
///     ]
/// );
/// assert_eq!(links[2].label.as_deref(), Some("details"));
/// ```
pub fn extract(message: &Message, options: Options) -> Vec<Link> {
    let mut found = Vec::new();
    let fields = [
        (&message.text, &message.entities),
        (&message.caption, &message.caption_entities),
    ];
    for (text, entities) in fields {
        let Some(text) = text.as_deref().filter(|text| !text.is_empty()) else {
            continue;
        };
        // Some libraries hand over entity types that print as "Type.TEXT_LINK".
        let entities: Vec<(&MessageEntity, String)> = entities
            .iter()
            .map(|e| (e, e.kind.rsplit('.').next().unwrap_or("").to_lowercase()))
            .collect();
        let masked = mask_labels(text, &entities);
        found.extend(find_links(masked.as_deref().unwrap_or(text), options));
        entity_links(text, &entities, &mut found);
    }
    if let Some(markup) = &message.reply_markup {
        button_links(markup, &mut found);
    }
    let mut seen = HashSet::new();
    let mut shown = HashSet::new();
    found.retain(|link| {
        if link.source == Source::Mention && !options.mentions {
            return false;
        }
        if link.source == Source::Spaced && shown.contains(&link.url) {
            return false;
        }
        if link.source == Source::Text {
            shown.insert(link.url.clone());
        }
        seen.insert((link.url.clone(), link.source, link.label.clone()))
    });
    found.sort_by_key(|link| link.source);
    found
}

/// The link that adds `bot` to a group (or channel) with the admin rights it
/// needs.
///
/// `bot` is the bot's username, with or without "@". See
/// [`GroupLinkOptions`] for the rights, the source tag and channel links.
/// Once the bot is added with a source, the group receives
/// `/start@<bot> <source>`, so the bot learns where the add came from.
///
/// # Errors
///
/// Returns an [`Error`] when `bot` is not a username, a right is not in
/// [`ADMIN_RIGHTS`], the source is malformed, or a channel link is given a
/// source or no rights.
///
/// ```
/// use targa_links::{add_to_group_link, classify, GroupLinkOptions, Kind};
///
/// let options = GroupLinkOptions {
///     rights: &["delete_messages", "restrict_members"],
///     source: Some("site"),
///     ..Default::default()
/// };
/// let url = add_to_group_link("@my_bot", &options).unwrap();
/// assert_eq!(url, "https://t.me/my_bot?startgroup=site&admin=delete_messages+restrict_members");
/// assert_eq!(classify(&url), Kind::Bot);
///
/// let plain = add_to_group_link("my_bot", &GroupLinkOptions::default()).unwrap();
/// assert_eq!(plain, "https://t.me/my_bot?startgroup");
///
/// assert!(add_to_group_link("not a bot", &GroupLinkOptions::default()).is_err());
/// ```
pub fn add_to_group_link(bot: &str, options: &GroupLinkOptions<'_>) -> Result<String, Error> {
    let name = bot.trim_matches(chars::is_space);
    let name = name.strip_prefix('@').unwrap_or(name);
    if !chars::is_username(name) {
        return Err(Error::BadUsername(bot.to_owned()));
    }
    let mut named = HashSet::new();
    let wanted: Vec<&str> = options
        .rights
        .iter()
        .copied()
        .filter(|right| named.insert(*right))
        .collect();
    let unknown: Vec<String> = wanted
        .iter()
        .filter(|right| !ADMIN_RIGHTS.contains(right))
        .map(|right| (*right).to_owned())
        .collect();
    if !unknown.is_empty() {
        return Err(Error::UnknownRights(unknown));
    }
    if let Some(source) = options.source {
        let allowed = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
        if !(1..=64).contains(&source.len()) || !source.bytes().all(allowed) {
            return Err(Error::BadSource);
        }
    }
    let mut query = if options.channel {
        if options.source.is_some() {
            return Err(Error::ChannelSource);
        }
        if wanted.is_empty() {
            return Err(Error::ChannelNeedsRight);
        }
        String::from("startchannel")
    } else {
        match options.source {
            Some(source) => format!("startgroup={source}"),
            None => String::from("startgroup"),
        }
    };
    if !wanted.is_empty() {
        query.push_str("&admin=");
        query.push_str(&wanted.join("+"));
    }
    Ok(format!("https://t.me/{name}?{query}"))
}

/// How [`findings_with`], [`app_links_with`], [`findings_markdown`] and
/// [`findings_html`] read a text.
///
/// Built with [`FindOptions::new`] and the methods below, so options can be
/// added later without breaking callers. (The older [`Options`] belongs to
/// [`extract`] and [`find_links`].)
///
/// ```
/// use targa_links::{findings_with, Confidence, FindOptions};
///
/// let options = FindOptions::new().allow("example.com").min_confidence(Confidence::Medium);
/// let found = findings_with("see docs.example.com/start and evil.example.net", &options);
/// assert_eq!(found.len(), 1);
/// assert_eq!(found[0].value, "https://evil.example.net");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FindOptions {
    /// Hosts that are the platform's own and are never reported. An entry
    /// covers the host itself and every subdomain: "example.com" covers
    /// "example.com", "www.example.com" and "a.b.example.com", but not
    /// "notexample.com" or "example.com.evil.example.net". The host is the one a
    /// browser would open, so `https://example.com@evil.example` is not covered.
    /// "t.me" also covers Telegram's other hosts, "telegram.me" and
    /// "telegram.dog".
    pub allow: Vec<String>,
    /// Report links written in full, with a scheme (`true` by default).
    pub plain: bool,
    /// Report links written without a scheme, such as "example.com/a"
    /// (`true` by default).
    pub schemeless: bool,
    /// Report disguised links: defanged, spaced out, spelled with "dot" or
    /// a dot look-alike, in fullwidth characters, or with invisible
    /// characters inside (`true` by default).
    pub disguised: bool,
    /// Report @usernames as links to Telegram accounts (`false` by default:
    /// on other platforms an @name is not a Telegram link).
    pub mentions: bool,
    /// Leave out links below this confidence ([`Confidence::Low`] by
    /// default, which reports everything).
    pub min_confidence: Confidence,
}

impl Default for FindOptions {
    fn default() -> Self {
        FindOptions {
            allow: Vec::new(),
            plain: true,
            schemeless: true,
            disguised: true,
            mentions: false,
            min_confidence: Confidence::Low,
        }
    }
}

impl FindOptions {
    /// The defaults: everything reported except @mentions, nothing allowed.
    ///
    /// ```
    /// use targa_links::FindOptions;
    ///
    /// assert_eq!(FindOptions::new(), FindOptions::default());
    /// ```
    pub fn new() -> Self {
        FindOptions::default()
    }

    /// Adds a host to the allow list (see [`FindOptions::allow`]). Case and
    /// a leading "*." or "." do not matter.
    ///
    /// ```
    /// use targa_links::{findings_with, FindOptions};
    ///
    /// let options = FindOptions::new().allow("myapp.example");
    /// assert!(findings_with("https://help.myapp.example/faq", &options).is_empty());
    /// assert_eq!(findings_with("https://myapp.example.evil.example", &options).len(), 1);
    /// assert_eq!(findings_with("https://myapp.example@evil.example", &options).len(), 1);
    /// ```
    #[must_use]
    pub fn allow(mut self, host: impl Into<String>) -> Self {
        self.allow.push(host.into());
        self
    }

    /// Turns links written in full, with a scheme, on or off.
    ///
    /// ```
    /// use targa_links::{findings_with, FindOptions};
    ///
    /// let options = FindOptions::new().plain(false);
    /// assert!(findings_with("https://example.com", &options).is_empty());
    /// ```
    #[must_use]
    pub fn plain(mut self, on: bool) -> Self {
        self.plain = on;
        self
    }

    /// Turns links written without a scheme on or off.
    ///
    /// ```
    /// use targa_links::{findings_with, FindOptions};
    ///
    /// let options = FindOptions::new().schemeless(false);
    /// let found = findings_with("example.com or https://example.org", &options);
    /// assert_eq!(found.len(), 1);
    /// assert_eq!(found[0].value, "https://example.org");
    /// ```
    #[must_use]
    pub fn schemeless(mut self, on: bool) -> Self {
        self.schemeless = on;
        self
    }

    /// Turns disguised links on or off.
    ///
    /// ```
    /// use targa_links::{findings_with, FindOptions};
    ///
    /// let options = FindOptions::new().disguised(false);
    /// assert!(findings_with("hxxp://example[.]com", &options).is_empty());
    /// ```
    #[must_use]
    pub fn disguised(mut self, on: bool) -> Self {
        self.disguised = on;
        self
    }

    /// Turns @mentions, read as Telegram links, on or off.
    ///
    /// ```
    /// use targa_links::{findings_with, FindOptions};
    ///
    /// let found = findings_with("write to @some_bot", &FindOptions::new().mentions(true));
    /// assert_eq!((found[0].label.as_str(), found[0].value.as_str()), ("telegram_bot", "https://t.me/some_bot"));
    /// assert!(found[0].has_reason("mention"));
    /// ```
    #[must_use]
    pub fn mentions(mut self, on: bool) -> Self {
        self.mentions = on;
        self
    }

    /// Sets the lowest confidence reported.
    ///
    /// ```
    /// use targa_links::{findings_with, Confidence, FindOptions};
    ///
    /// // "yes.no" ends like a Norwegian domain; it is reported as a hint only.
    /// assert_eq!(findings_with("yes.no", &FindOptions::new())[0].confidence, Confidence::Low);
    /// assert!(findings_with("yes.no", &FindOptions::new().min_confidence(Confidence::Medium)).is_empty());
    /// ```
    #[must_use]
    pub fn min_confidence(mut self, lowest: Confidence) -> Self {
        self.min_confidence = lowest;
        self
    }

    /// Is `host` on the allow list?
    fn allows(&self, host: &str) -> bool {
        self.allow.iter().any(|entry| {
            let entry = entry.trim().trim_start_matches("*.").trim_matches('.');
            let tail = host.len().checked_sub(entry.len()).and_then(|at| host.get(at..));
            let whole = !entry.is_empty() && tail.is_some_and(|tail| tail.eq_ignore_ascii_case(entry));
            whole && (host.len() == entry.len() || host[..host.len() - entry.len()].ends_with('.'))
        })
    }

    /// Is a link written this way wanted?
    fn wants(&self, flags: u16) -> bool {
        if flags & find::DISGUISES != 0 {
            self.disguised
        } else if flags & find::SCHEME != 0 {
            self.plain
        } else {
            self.schemeless
        }
    }
}

/// The reasons that say how a link was written, from the scanner's flags.
fn written(flags: u16) -> Vec<Reason> {
    let all = [
        (
            find::DEFANGED,
            "defanged",
            "The link is written with brackets around a dot or with \"hxxp\", so apps do not make it clickable.",
        ),
        (
            find::SPACED,
            "spaced",
            "The link is broken up with spaces, so apps do not make it clickable.",
        ),
        (
            find::DOT_WORD,
            "dot_as_word",
            "The dot of the link is written as the word \"dot\".",
        ),
        (
            find::DOT_LOOKALIKE,
            "dot_lookalike",
            "A character that looks like a dot stands in for the dot of the link.",
        ),
        (
            find::FULLWIDTH,
            "fullwidth",
            "The link is written with fullwidth or other compatibility characters.",
        ),
        (
            find::INVISIBLE,
            "invisible_characters",
            "Invisible characters are placed inside the link.",
        ),
        (
            find::UNCOMMON_TLD,
            "uncommon_tld",
            "The name ends like a domain, but the ending is also an ordinary word or file type, so this may not be a link.",
        ),
        (
            find::MISSING_SPACE,
            "missing_space",
            "This reads like two sentences with the space after the full stop left out, so it may not be a link.",
        ),
        (
            find::CODE_NAME,
            "code_name",
            "The name starts the way a property is read in code (\"self.\", \"s.\"), so it may not be a link.",
        ),
        (
            find::PRODUCT_NAME,
            "product_name",
            "The name is also the name of a well-known product, so this may not be a link.",
        ),
    ];
    let mut reasons = Vec::new();
    if flags & find::SCHEME == 0 {
        reasons.push(apps::reason(
            "no_scheme",
            "The link is written without \"http://\" or \"https://\".",
        ));
    } else if flags & find::DISGUISES == 0 {
        reasons.push(apps::reason("plain", "The link is written in full, with its scheme."));
    }
    for (flag, code, detail) in all {
        if flags & flag != 0 {
            reasons.push(apps::reason(code, detail));
        }
    }
    reasons
}

/// The host a browser opens for `link`, for the allow list.
fn opened_host(link: &AppLink) -> String {
    parse::split(&link.url).map_or_else(String::new, |split| split.host)
}

/// A link found by the scanner, labelled. `None` when the options leave it out.
fn found_link(hit: find::Hit, options: &FindOptions) -> Option<AppLink> {
    if !options.wants(hit.flags) || hit.confidence < options.min_confidence {
        return None;
    }
    let mut link = app_link(&hit.url);
    // Telegram's other hosts ("telegram.me") count as "t.me", as in `Link::host`.
    if options.allows(&opened_host(&link)) || options.allows(&link.host) {
        return None;
    }
    link.span = Some(Span::new(hit.start, hit.end));
    link.confidence = hit.confidence;
    let about_url = std::mem::replace(&mut link.reasons, written(hit.flags));
    link.reasons.extend(about_url);
    Some(link)
}

/// Every link in `text`, each with the app it leads to, where it sits and
/// how it was written. [`app_links_with`] with the default options.
///
/// ```
/// use targa_links::{app_links, Form};
///
/// let text = "new group: chat . whatsapp . com / AbCdEf123";
/// let links = app_links(text);
/// assert_eq!(links[0].url, "https://chat.whatsapp.com/AbCdEf123");
/// assert_eq!((links[0].app.as_str(), links[0].form), ("whatsapp", Form::Invite));
/// assert_eq!(links[0].handle_or_code.as_deref(), Some("AbCdEf123"));
/// assert_eq!(links[0].span.unwrap().slice(text), Some("chat . whatsapp . com / AbCdEf123"));
/// assert!(links[0].has_reason("spaced"));
/// ```
pub fn app_links(text: &str) -> Vec<AppLink> {
    app_links_with(text, &FindOptions::default())
}

/// Every link in `text` as an [`AppLink`], read as `options` say.
///
/// The same links as [`findings_with`], with the app, form, host and handle
/// or code as separate fields. Links come in the order they stand in the
/// text.
///
/// ```
/// use targa_links::{app_links_with, Confidence, FindOptions};
///
/// let options = FindOptions::new().allow("discord.com");
/// let links = app_links_with("discord.com/invite/abc and discord.gg/xyz", &options);
/// assert_eq!(links.len(), 1);
/// assert_eq!(links[0].label(), "discord_invite");
/// assert_eq!(links[0].confidence, Confidence::High);
/// ```
pub fn app_links_with(text: &str, options: &FindOptions) -> Vec<AppLink> {
    let hits = find::scan(text, apps::Rules::get());
    let mut links: Vec<AppLink> = hits.into_iter().filter_map(|hit| found_link(hit, options)).collect();
    if options.mentions && options.min_confidence <= Confidence::Medium && !options.allows("t.me") {
        let mut taken = links.iter().filter_map(|link| link.span).peekable();
        let mut mentions = Vec::new();
        for name in scan::mentions(text) {
            // `name` is a piece of `text`; the "@" stands just before it.
            let start = (name.as_ptr() as usize - text.as_ptr() as usize).saturating_sub(1);
            let span = Span::new(start, start + 1 + name.len());
            while taken.peek().is_some_and(|other| other.end <= span.start) {
                taken.next();
            }
            if taken.peek().is_some_and(|other| other.start < span.end) {
                continue; // Inside a link already found.
            }
            let mut link = app_link(&format!("https://t.me/{name}"));
            link.span = Some(span);
            link.confidence = Confidence::Medium;
            link.reasons = vec![apps::reason("mention", "An @username, which Telegram opens as a link.")];
            mentions.push(link);
        }
        links.extend(mentions);
        links.sort_by_key(|link| link.span.map(|span| span.start));
    }
    links
}

/// Every link in `text`, as the [`Finding`] the Targa tools share.
/// [`findings_with`] with the default options.
///
/// One finding per link, in the order they stand in the text:
///
/// - `kind` is [`FindingKind::Link`];
/// - `label` says which app the link leads to and what it does there
///   ("whatsapp_invite", "telegram_bot", ...; see [`AppLink::label`]), or
///   "web";
/// - `value` is the link as a normal absolute URL, whatever way it was
///   written;
/// - `span` is where it sits in `text`, in bytes;
/// - `confidence` says how sure the scanner is that this is a link;
/// - `reasons` say how it was written (`plain`, `no_scheme`, `spaced`,
///   `defanged`, `dot_as_word`, `dot_lookalike`, `fullwidth`,
///   `invisible_characters`), what stands out about it (`shortener`,
///   `punycode_host`, `ip_host`, `credentials_in_url`) and why it may not
///   be a link after all (`uncommon_tld`, `product_name`).
///
/// ```
/// use targa_links::{findings, Confidence, FindingKind};
///
/// let text = "Écrivez-nous: wa . me/12025550123 ou hxxps://discord[.]gg/AbCd, сайт ｅｘａｍｐｌｅ．ｃｏｍ";
/// let found = findings(text);
/// let seen: Vec<_> = found.iter().map(|f| (f.label.as_str(), f.value.as_str())).collect();
/// assert_eq!(
///     seen,
///     [
///         ("whatsapp_message", "https://wa.me/12025550123"),
///         ("discord_invite", "https://discord.gg/AbCd"),
///         ("web", "https://example.com"),
///     ]
/// );
/// assert_eq!(found[0].kind, FindingKind::Link);
/// assert_eq!(found[0].span.unwrap().slice(text), Some("wa . me/12025550123"));
/// assert_eq!(found[1].span.unwrap().slice(text), Some("hxxps://discord[.]gg/AbCd"));
/// assert_eq!(found[2].span.unwrap().slice(text), Some("ｅｘａｍｐｌｅ．ｃｏｍ"));
/// assert!(found[0].has_reason("spaced") && found[1].has_reason("defanged") && found[2].has_reason("fullwidth"));
/// assert_eq!(found[0].confidence, Confidence::High);
///
/// // Honest text stays honest.
/// assert!(findings("Fixed in main.rs, see report.pdf (v1.2.3), e.g. at 3.14. Mail me: a@example.com").is_empty());
/// ```
pub fn findings(text: &str) -> Vec<Finding> {
    findings_with(text, &FindOptions::default())
}

/// Every link in `text` as a [`Finding`], read as `options` say: an allow
/// list, which ways of writing a link to report, the lowest confidence.
///
/// ```
/// use targa_links::{findings_with, FindOptions};
///
/// let options = FindOptions::new().allow("myforum.example").mentions(true);
/// let found = findings_with("myforum.example/t/42, t[.]me/+AbCdEf and @some_channel", &options);
/// let labels: Vec<_> = found.iter().map(|f| f.label.as_str()).collect();
/// assert_eq!(labels, ["telegram_invite", "telegram_profile"]);
/// ```
pub fn findings_with(text: &str, options: &FindOptions) -> Vec<Finding> {
    app_links_with(text, options).into_iter().map(Finding::from).collect()
}

/// The links behind words in `marked`, then the links in the rest of the
/// text, in order.
fn marked_findings(text: &str, marked: Vec<markup::Marked>, options: &FindOptions) -> Vec<Finding> {
    let rules = apps::Rules::get();
    // The text without the marked links, every other byte in its place.
    let mut rest = String::with_capacity(text.len());
    let mut copied = 0;
    let mut found = Vec::new();
    for link in marked {
        rest.push_str(&text[copied..link.start]);
        rest.extend(std::iter::repeat(' ').take(link.end - link.start));
        copied = link.end;
        // The target counts when it reads as a link from its first character.
        let hits = find::scan(&link.target, rules);
        let Some(hit) = hits.into_iter().next().filter(|hit| hit.start == 0) else {
            continue;
        };
        let Some(mut target) = found_link(hit, options) else {
            continue;
        };
        target.span = Some(Span::new(link.start, link.end));
        target.confidence = Confidence::High;
        if let Some(label) = link.label.as_deref() {
            target.reasons.push(apps::reason(
                "behind_text",
                "The link is behind other words or an image.",
            ));
            if is_deceptive(label, &target.url) {
                target.reasons.push(apps::reason(
                    "label_mismatch",
                    "The words shown read as a different link than the one they lead to.",
                ));
            }
        }
        found.push(Finding::from(target));
    }
    rest.push_str(&text[copied..]);
    found.extend(findings_with(&rest, options));
    found.sort_by_key(|finding| finding.span.map(|span| span.start));
    found
}

/// Every link in Markdown `text`: the targets of `[words](url)` and
/// `![alt](url)`, and the links written in the rest of the text.
///
/// A link behind words spans the whole `[words](url)`, has high confidence
/// and the reason `behind_text`; when the words themselves read as a
/// different link ([`is_deceptive`]) it also has `label_mismatch`. The
/// words are not searched for links of their own. Targets without a host,
/// such as "/page" or "#top", are left out.
///
/// ```
/// use targa_links::{findings_markdown, FindOptions};
///
/// let text = "Log in at [paypal.com](https://paypa1.example/login) or [our group](https://chat.whatsapp.com/AbC), see also example.org";
/// let found = findings_markdown(text, &FindOptions::new());
/// assert_eq!(found.len(), 3);
/// assert_eq!(found[0].value, "https://paypa1.example/login");
/// assert!(found[0].has_reason("behind_text") && found[0].has_reason("label_mismatch"));
/// assert_eq!(found[0].span.unwrap().slice(text), Some("[paypal.com](https://paypa1.example/login)"));
/// assert_eq!(found[1].label, "whatsapp_invite");
/// assert!(!found[1].has_reason("label_mismatch"));
/// assert_eq!(found[2].value, "https://example.org");
/// ```
pub fn findings_markdown(text: &str, options: &FindOptions) -> Vec<Finding> {
    marked_findings(text, markup::markdown(text), options)
}

/// Every link in HTML `text`: the `href` of each `<a>`, and the links
/// written in the rest of the text (also inside other tags).
///
/// A link in an `<a>` spans the element up to its `</a>`, has high
/// confidence and the reason `behind_text`; when the words inside read as a
/// different link ([`is_deceptive`]) it also has `label_mismatch`.
/// Character references in the `href` and the words (`&amp;`, `&#46;`) are
/// read. This is a reader for message markup, not an HTML parser: comments,
/// scripts and styles are read as text.
///
/// ```
/// use targa_links::{findings_html, FindOptions};
///
/// let text = r#"<p>Visit <a href="https://t.me/+AbCdEf">telegram.org</a> or <a href='/help'>help</a></p>"#;
/// let found = findings_html(text, &FindOptions::new());
/// assert_eq!(found.len(), 1);
/// assert_eq!((found[0].label.as_str(), found[0].value.as_str()), ("telegram_invite", "https://t.me/+AbCdEf"));
/// assert!(found[0].has_reason("label_mismatch"));
/// assert_eq!(found[0].span.unwrap().slice(text), Some(r#"<a href="https://t.me/+AbCdEf">telegram.org</a>"#));
/// ```
pub fn findings_html(text: &str, options: &FindOptions) -> Vec<Finding> {
    marked_findings(text, markup::html(text), options)
}

/// The examples in the README, run as tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
