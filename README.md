# targa-links

[![CI](https://github.com/targaxyz/targa-links-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/targaxyz/targa-links-rs/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/targa-links)](https://crates.io/crates/targa-links)
[![docs.rs](https://img.shields.io/docsrs/targa-links)](https://docs.rs/targa-links)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

Find every link in a chat message, including the hidden and disguised ones, in Rust.

Spam, scams and abuse rarely show their link plainly. It sits behind innocent
words, on an inline button, in an @mention, or broken up as "t . me/+AbC" so
the app does not make it clickable and a link filter does not see it. This
crate reads a message and returns every link with what it is and where it
was, so you can decide what to allow.

Today it understands Telegram's link formats in depth. Labels for other chat
apps' links are planned; until then a link to anywhere else is labelled `web`.

## Install

```sh
cargo add targa-links
```

To read a Telegram Bot API message straight from JSON, turn on the `serde`
feature: `cargo add targa-links --features serde`.

## Example

```rust
use targa_links::{add_to_group_link, classify, extract};
use targa_links::{GroupLinkOptions, InlineKeyboardButton, Kind, Message, MessageEntity, Options};

let message = Message {
    text: Some("Free gift: t . me/+Secret, details here".into()),
    // "details" hides a link; offsets count UTF-16 units, as Telegram sends them.
    entities: vec![MessageEntity::text_link(27, 7, "https://evil.example")],
    reply_markup: Some(vec![vec![InlineKeyboardButton::url("Claim", "https://t.me/claim_bot?start=x")]].into()),
    ..Message::default()
};

let links = extract(&message, Options::default());
let found: Vec<String> = links.iter().map(|l| format!("{} {} {}", l.source, l.kind, l.url)).collect();
assert_eq!(
    found,
    [
        "spaced invite https://t.me/+Secret",
        "hidden web https://evil.example",
        "button bot https://t.me/claim_bot?start=x",
    ]
);

assert_eq!(classify("t.me/addlist/abc"), Kind::Folder);

let options = GroupLinkOptions {
    rights: &["delete_messages", "restrict_members"],
    source: Some("site"),
    ..Default::default()
};
assert_eq!(
    add_to_group_link("my_bot", &options).unwrap(),
    "https://t.me/my_bot?startgroup=site&admin=delete_messages+restrict_members"
);
```

With the `serde` feature, the JSON Telegram sends is the message:

```rust,ignore
let message: targa_links::Message = serde_json::from_str(json)?;
let risky = targa_links::extract(&message, Default::default())
    .into_iter()
    .any(|link| matches!(link.kind, Kind::Invite | Kind::Folder | Kind::Proxy) || link.deceptive);
```

## What it finds

`extract` reads the text or caption of a message, its entities and its inline
keyboard. Each link comes with a `source` that says where it was:

| `Source` | Where the link was |
|---|---|
| `Text` | Shown in the text: `https://example.com`, `example.com/a`, `t.me/name`, `tg://...`. |
| `Spaced` | A Telegram link broken up so it is not clickable: "t . me/x", "t[.]me/x", "t(.)me/x", "t dot me/x", with dot look-alikes and invisible characters in between. |
| `Hidden` | Behind other words (a `text_link` entity). |
| `Mention` | An @username, or a mention of a user who has no username. |
| `Button` | An inline button: URL, login and web app buttons. |

Each link appears once per source, grouped in the order above. `find_links`
does the same for plain text, where only `Text`, `Spaced` and `Mention` exist.

## How it labels

`classify`, and the `kind` of every link found, is one of:

| `Kind` | What the link points to |
|---|---|
| `Invite` | A private group or channel invite: `t.me/+AbC…`, `t.me/joinchat/…`, `tg://join?invite=…`. |
| `Folder` | A chat folder that adds several chats at once: `t.me/addlist/…`. |
| `Bot` | A bot, from a start parameter (`?start=`, `?startgroup`) or a username ending in "bot". |
| `MiniApp` | A mini app: `?startapp`, `t.me/<bot>/<app>`, a web app button. |
| `Username` | A public user, group or channel: `t.me/name`, `name.t.me`, `tg://resolve?domain=name`. |
| `User` | A user by numeric id: `tg://user?id=…`. |
| `Message` | A message or story: `t.me/name/123`, `t.me/c/…`. |
| `Phone` | A phone number link: `t.me/+15551234567`. |
| `Proxy` | A proxy server setting: `t.me/proxy?…`, `t.me/socks?…`. |
| `Telegram` | Any other Telegram link (stickers, themes, boosts, ...). |
| `Web` | Everything else. |

It covers `t.me`, `telegram.me`, `telegram.dog`, `<name>.t.me` and `tg:`
links. The host is read as a browser reads it, so `https://t%2Eme/+x` and
`https://ｔ.ｍｅ/+x` are invites, and `https://evil.example\@t.me/x` is not a
Telegram link.

A `Link` also carries the `host`, the `username` and `param` (invite hash,
folder slug or start parameter) of a Telegram link, the `label` (the words
shown instead of the link, for hidden links and buttons) and `deceptive`:
true when the label itself reads as a different link, such as the words
"telegram.org" leading to "telegrarn.org".

## Options

| Where | Option | Meaning |
|---|---|---|
| `extract`, `find_links` | `Options { mentions }` | `true` by default. `false` leaves @mentions out. |
| `add_to_group_link` | `GroupLinkOptions { rights }` | Admin rights to ask for, names from `ADMIN_RIGHTS`. |
| | `GroupLinkOptions { source }` | A tag of 1 to 64 letters, digits, "_" or "-". Once the bot is added, the group receives `/start@my_bot <source>`, so the bot learns where the add came from. |
| | `GroupLinkOptions { channel }` | Build a link for a channel: needs at least one right, takes no source. |

`add_to_group_link` returns an `Error` for a name that is not a username, an
unknown right or a malformed source.

Cargo features: `serde` (off by default) adds `Deserialize` for `Message` and
its parts, and `Serialize` and `Deserialize` for `Link`, `Kind` and `Source`.
Kinds and sources are written as the Python and JavaScript ports name them
("mini_app", "hidden").

## Limits

- It finds and labels links; it does not know whether a site or account is
  safe. You decide what to allow.
- `kind` is read from the link alone. `Bot` from a username ending in "bot"
  is a strong hint (Telegram requires it of bot usernames), but only the Bot
  API can tell whether an account really is a bot.
- A bare domain in plain text counts as a link when it ends in a real
  top-level domain (IANA list, bundled). File names whose extension is also a
  country domain, such as "readme.md", count too, as Telegram does.
- Spaced-out detection covers Telegram links only ("t . me", "telegram . me"),
  with dots, brackets, "dot" and common dot look-alikes. Words split across
  messages, links inside images or QR codes, and links written out in other
  scripts are out of scope.
- `Message` mirrors the Bot API. Other shapes (TDLib, MTProto objects) are
  not supported; fill the struct yourself.
- `add_to_group_link` checks names and formats only; Telegram decides what
  the person adding the bot may grant.
- No function panics and there is no `unsafe` code. Entity offsets outside
  the text are cut to it, and half an emoji reads as U+FFFD. The scanners do
  not backtrack: the time taken grows in step with the size of the message
  plus the links returned. `tests/pathological.rs` and the fuzz target under
  `fuzz/` (`cargo +nightly fuzz run extract`) check both.

### Differences from the Python package

The crate gives the same answers as the Python package
[targa-links](https://github.com/targaxyz/targa-links) of the same version
and its [JavaScript port](https://github.com/targaxyz/targa-links-js): the
tests replay 653 recorded cases from Python (`tests/vectors.json`). What
differs:

- **Unicode version.** Which characters are letters or digits, and how a
  host folds under NFKC, follow the Unicode tables of the two Unicode crates
  below; Python uses the tables of its own build. They agree on every
  character both know; a character added to Unicode after your Python was
  built counts as a letter here and not there.
- **Typed input.** Python reads dicts and objects by field name; this crate
  takes the `Message` struct. Offsets are `usize`, so a negative offset
  cannot be written, and a `text_mention` needs a numeric user id.
- **Errors.** `add_to_group_link` returns `Result<String, Error>` where
  Python raises `ValueError`.

## How it compares

- [`linkify`](https://crates.io/crates/linkify) finds URLs and email
  addresses in plain text and gives their positions. Choose it for general
  text that is not a chat message. It reads text only: it does not see
  entities or buttons, does not rejoin spaced-out links and does not say
  what a Telegram link points to.
- [`url`](https://crates.io/crates/url) parses one URL by the WHATWG URL
  Standard into scheme, host, path and query. Choose it when you already
  have the URL and need its parts, or need to resolve and rewrite URLs. It
  does not look for links in text or messages.
- This crate finds the links in a message (text, hidden, buttons, mentions,
  spaced-out), labels Telegram links by kind, flags deceptive labels and
  builds add-to-group links. It is not a general URL parser: it reads just
  enough of a URL to tell where it leads.

## Dependencies

- [`unicode-normalization`](https://crates.io/crates/unicode-normalization):
  NFKC, to fold a host such as "ｔ.ｍｅ" to "t.me" as a browser does.
- [`unicode-properties`](https://crates.io/crates/unicode-properties):
  whether a character is a letter or a number in any script, for domain
  names such as "пример.рф" and for word boundaries. The standard library's
  `char::is_alphanumeric` also counts combining marks and would give other
  answers than the Python package.
- [`serde`](https://crates.io/crates/serde), optional, behind the `serde`
  feature.

No regular expression engine and no punycode decoder: the scanners are
written by hand, and the bundled list of top-level domains holds
internationalized names in both forms ("xn--p1ai" and "рф").

Minimum supported Rust version: 1.71.

## How the data is updated

`src/tlds.json` is IANA's
[list of top-level domains](https://data.iana.org/TLD/tlds-alpha-by-domain.txt),
embedded at compile time. `python3 scripts/update_tlds.py` downloads the
current list and rewrites the file in the format the Python package uses;
its `source` field records IANA's version line. Link formats follow
Telegram's [deep link documentation](https://core.telegram.org/api/links).
`tests/vectors.json` is a copy of the JavaScript port's `test/vectors.json`,
recorded from the Python package by that port's `scripts/make-vectors.py`.

## Licence

MIT, see [LICENSE](LICENSE).

Built and used by Targa (https://targa.dev)
