# targa-links

[![CI](https://github.com/targaxyz/targa-links-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/targaxyz/targa-links-rs/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/targa-links)](https://crates.io/crates/targa-links)
[![docs.rs](https://img.shields.io/docsrs/targa-links)](https://docs.rs/targa-links)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

Finds every link in a message on any platform, including hidden and disguised
ones, and says which app it leads to. In Rust.

Spam, scams and abuse rarely show their link plainly. It is written as
`hxxp://example[.]com` or `wa . me/1555…` so the app does not make it
clickable and a link filter does not see it, set in fullwidth letters, split
by invisible characters, or put behind innocent words. People who want to
move a conversation off a dating app, a job board or a marketplace do the
same with a WhatsApp, Telegram or Discord link.

This crate reads the text and returns every link as a normal URL, with its
place in the text, how sure it is, how the link was written, and what it
leads to: a WhatsApp invite, a Telegram bot, a Discord server, a Signal
chat, or a plain website. You decide what to allow.

## Install

```sh
cargo add targa-links
```

The `serde` feature adds JSON for the results, and reads a Telegram Bot API
message straight from JSON: `cargo add targa-links --features serde`.

## Example

```rust
use targa_links::{findings, findings_with, Confidence, FindOptions};

let text = "Écris-moi 👉 wa . me/12025550123 ou hxxps://discord[.]gg/AbCd, site: ｅｘａｍｐｌｅ．ｃｏｍ";
let found = findings(text);

let seen: Vec<_> = found.iter().map(|f| (f.label.as_str(), f.value.as_str())).collect();
assert_eq!(
    seen,
    [
        ("whatsapp_message", "https://wa.me/12025550123"),
        ("discord_invite", "https://discord.gg/AbCd"),
        ("web", "https://example.com"),
    ]
);

// Where it was, in bytes of the original text, and how it was written.
assert_eq!(found[0].span.unwrap().slice(text), Some("wa . me/12025550123"));
assert_eq!(found[0].confidence, Confidence::High);
assert!(found[0].has_reason("spaced"));
assert!(found[1].has_reason("defanged"));
assert!(found[2].has_reason("fullwidth"));

// Honest text stays honest.
assert!(findings("Fixed in main.rs, see report.pdf (v1.2.3), e.g. at 3.14. Mail: a@example.com").is_empty());

// Your own links are not findings.
let options = FindOptions::new().allow("myapp.example");
assert!(findings_with("see help.myapp.example/faq", &options).is_empty());
```

Try it on your own text:

```sh
cargo run --example findings -- "join t . me/+AbC or hxxp://example[.]com"
```

## What you get

`findings(text)` returns one [`Finding`](https://docs.rs/targa-finding) per
link, in the order they stand in the text. `Finding` is the result type all
Targa tools share, so findings from several tools fit in one list.

| Field | What it holds |
|---|---|
| `kind` | Always `link` (`FindingKind::Link`). |
| `label` | The app and what the link does there, such as `whatsapp_invite`; `web` for any other website. |
| `value` | The link as a normal absolute URL, however it was written. |
| `span` | Where it sits in the text, as a byte range. `span.slice(text)` gives the piece; `span.chars(text)` and `span.utf16(text)` give the range as Python and JavaScript count. |
| `confidence` | `high`, `medium` or `low`: how sure the scanner is that this is a link. |
| `reasons` | Why: stable codes such as `spaced` or `shortener`, each with one plain sentence. |

`app_links(text)` returns the same links as `AppLink`, with `app`, `form`,
`url`, `host`, `handle_or_code` (the phone number, username, invite code or
meeting number) and, for Telegram links, the `telegram` kind as separate
fields. `app_link(url)` reads one URL you already have.

## Apps and forms

A label has two parts: the app and the form.

| Form | What the link does |
|---|---|
| `invite` | Joins a group, channel, community, server or meeting. |
| `profile` | Opens one person or account. |
| `message` | Opens a chat to a phone number or a user. |
| `bot` | Opens a bot or an app inside the chat app. |
| `web` | Anything else on the app's own site, such as `discord_web`. A link to any other site is just `web`. |

| App | Label starts with | Links read |
|---|---|---|
| WhatsApp | `whatsapp_` | `wa.me/<number>`, `api.whatsapp.com/send?phone=`, `chat.whatsapp.com/<code>`, `whatsapp.com/channel/<code>`, `wa.link/<code>`, `whatsapp://send?phone=` |
| Telegram | `telegram_` | `t.me`, `telegram.me`, `telegram.dog`, `<name>.t.me`, `tg://`: see [Telegram in depth](#telegram-in-depth) |
| Discord | `discord_` | `discord.gg/<code>`, `discord.com/invite/<code>`, `discordapp.com/invite/<code>`, `dsc.gg/<code>`, `discord.com/users/<id>` |
| Signal | `signal_` | `signal.me/#p/<number>`, `signal.me/#eu/<code>`, `signal.group/#<code>`, `sgnl://` |
| LINE | `line_` | `line.me/ti/p/<id>`, `line.me/R/ti/g/<code>`, `line.me/ti/g2/<code>`, `lin.ee/<code>`, `page.line.me/<id>`, `line://` |
| Messenger | `messenger_` | `m.me/<user>`, `m.me/j/<code>`, `messenger.com/t/<user>`, `fb-messenger://` |
| Instagram | `instagram_` | `instagram.com/<user>`, `ig.me/m/<user>`, `ig.me/j/<code>`, `instagram://user?username=` |
| WeChat | `wechat_` | `weixin://dl/chat?<id>`, `u.wechat.com/<code>`, `weixin.qq.com/r/<code>`, `weixin.qq.com/g/<code>` |
| Snapchat | `snapchat_` | `snapchat.com/add/<user>`, `t.snapchat.com/<code>`, `snapchat://add/<user>` |
| Viber | `viber_` | `viber://chat?number=`, `viber://add?number=`, `viber://pa?chatURI=`, `invite.viber.com/?g2=<code>`, `vb.me/<code>` |
| Skype | `skype_` | `join.skype.com/<code>`, `join.skype.com/invite/<code>`, `skype:<user>` |
| Zoom | `zoom_` | `zoom.us/j/<number>` (and on subdomains), `zoom.us/my/<name>`, `zoommtg://` |
| Google Meet | `meet_` | `meet.google.com/<code>` |
| Microsoft Teams | `teams_` | `teams.microsoft.com/l/meetup-join/…`, `teams.live.com/meet/<code>` |
| Slack | `slack_` | `join.slack.com/t/<team>/shared_invite/<code>` |
| KakaoTalk | `kakaotalk_` | `open.kakao.com/o/<code>`, `open.kakao.com/me/<name>`, `pf.kakao.com/<id>` |
| Threema | `threema_` | `threema.id/<id>` |
| QQ | `qq_` | `wpa.qq.com/msgrd?uin=<number>` |
| VK | `vk_` | `vk.me/<user>`, `vk.me/join/<code>` |

`targa_links::apps()` lists the app names at run time. The rules live in a
data file, not in code: see [Adding an app](#adding-an-app).

A Telegram link maps to a form as follows: invites and chat folders are
`invite`, bots and mini apps `bot`, usernames and users `profile`, phone
number links `message`, everything else `web`. `AppLink::telegram` keeps the
exact kind.

## Disguises it reads

| Written as | Example | Reason code |
|---|---|---|
| In full | `https://example.com/a` | `plain` |
| Without a scheme | `example.com/a`, `t.me/name` | `no_scheme` |
| Defanged | `hxxp://…`, `hxxps://…`, `example[.]com`, `example(.)com`, `example{.}com`, `example[dot]com`, `example (dot) com`, `http[:]//…`, `https[://]…` | `defanged` |
| Spaced out | `t . me / name`, `wa . me/1555…`, `https : // example . com`, `example .com` | `spaced` |
| Dot as a word | `example dot com`, `www dot example dot org`, `example точка ru/x` | `dot_as_word` |
| Dot look-alike | `t,me/name`, `t·me/name` (only for hosts of known apps and shorteners) | `dot_lookalike` |
| Fullwidth and other compatibility characters | `ｅｘａｍｐｌｅ．ｃｏｍ`, `example。com` | `fullwidth` |
| Invisible characters inside | `exam<zero width space>ple.com` | `invisible_characters` |

Inside brackets, "dot" may also be `точка`, `punto`, `ponto`, `punkt` or
`点`. Several disguises can be combined; each one adds its reason.

What stands out about the link itself is a reason too:

| Reason code | Meaning |
|---|---|
| `shortener` | The host is a link shortener (`bit.ly`, `t.co`, `tinyurl.com`, `cutt.ly`, `is.gd`, `rb.gy`, … 40 in all), so the destination is not visible. |
| `punycode_host` | The host is an encoded international name (`xn--…`), which can imitate another name. |
| `ip_host` | The link leads to a numeric address instead of a domain name. |
| `credentials_in_url` | A user name stands before the host (`https://paypal.com@evil.example`), which can hide where the link leads. |
| `behind_text`, `label_mismatch` | From the Markdown and HTML readers: the link is behind other words; the words read as a different link. |
| `mention` | An @username read as a Telegram link (only with `mentions(true)`). |
| `uncommon_tld`, `missing_space`, `code_name`, `product_name` | Why a low-confidence finding may not be a link after all; see below. |

Codes are stable; the sentences that come with them may be reworded.

## What counts as a link

Honest text is full of things that look like links: file names, version
numbers, a full stop with no space after it. These rules decide, and the
tests hold both sides of each.

**With a scheme** (`https://`, `http://`, `tg://`, an app's own scheme such
as `whatsapp://`): always a link.

**Without a scheme**, a name is a link only when it ends in a real top-level
domain (IANA's list, bundled) and does not look like something else:

- Not a link: `report.pdf`, `index.js` (no such top-level domain); `main.rs`,
  `README.md`, `setup.py`, `photos.zip`, `user.name`, `logger.info` (the
  ending is a top-level domain, but also a file type or a common name in
  code); `3.14`, `v1.2.3`, `192.168.1.1` (numbers); `end.Start`, `Stop.Now`
  (a capital after a full stop starts a sentence); `ok.thanks` (no such
  top-level domain); `e.g.`, `a.m.`, `e.g.it` (initials); `i18n.CODES` (a
  constant in code); `a@example.com` (an email address: left to a contacts tool);
  `@john.doe` and `john.doe` (usernames).
- `Node.js`, `Vue.js` are not links. `asp.net` and `socket.io` are product
  names that are also real domains: reported with low confidence and the
  reason `product_name`.
- A link when something else says so: a path (`example.it/login`), `www.` in
  front, a host of a known app or shortener, or a name with a digit or a
  hyphen in it (`bonus777.top`, `cheap-pills.live`).

**Brackets** (`example[.]com`, `example(dot)com`): a link whenever the
ending is a real top-level domain. Nobody writes this by accident. When the
brackets are set apart by spaces (`a dot (.) as decimal separator`), the
ending must also be a common top-level domain or be followed by a path.

**"dot" as a bare word**: `name dot com` is a link only when the text around
it says so. "polka dot com…" is not.

- A link with medium confidence or higher: a scheme or `www` in front
  (`www dot example dot org`), a path behind (`example dot com/login`), a
  host of a known app (`t dot me/name`), two spelled dots in a row ending in
  a common top-level domain (`mail dot example dot com`), a name with a
  digit or hyphen (`cheap-pills dot net`), or simply `name dot com`, since
  "dot com" is not otherwise a pair of words, unless the name is on a short
  stop list (`the dot com bubble`, `a dot com startup`, `polka dot com`).
- Low confidence: `name dot net`, `name dot org` and other common endings
  ("I like dot net" is about a framework).
- Not a link: everything else (`this dot that`, `polka dot online`).

**Spaces around the dot**: `t . me / name` is a link because the host is a
known app's and a path follows. `example . com/login` and `www . example . it`
are links. A lone `example . com`, `example .com` or `example. com` is
reported with low confidence only, and only for `com`, `net` and `org`,
because "I went home . it was late" must not become `home.it`.

## Confidence

| Confidence | When |
|---|---|
| `high` | An explicit scheme; a host of a known app or shortener; a defanged link; a spaced-out link to a known app. Honest text almost never looks like this. |
| `medium` | No scheme, ending in a common top-level domain that is not also an everyday word (`.com`, `.net`, `.org`, `.ru`, `.de`, `.co.uk`, … 68 in `data/hosts.json`), or any real top-level domain with a path, `www.` or a made-up looking name. |
| `low` | Could well be innocent: an ending that is also an everyday word or less common (`yes.no`, `example.io`, `example.top`), a first word that often ends a sentence (`ok.com`), a name code uses before a dot (`self.de`), a product name, a lone spaced-out `example . com`. Use it as a hint or for a score. |

`FindOptions::new().min_confidence(Confidence::Medium)` leaves the hints out.

### Measured

Two corpora are part of the test suite, as JSON so that other languages can
replay them:

- `tests/innocent.json`: 342 ordinary lines in some 25 languages (chat,
  listings, code, file names, prices, versions, abbreviations, sentences
  with a space missing after the full stop). **0** give a medium or high
  finding; 27 lines give a low-confidence hint.
- `tests/disguised.json`: 334 lines, each holding one link written in one of
  some 30 ways, with the URL and label expected. **321 (96.1%)** are found
  with the exact URL and label, **314 (94.0%)** at medium or high
  confidence. The 13 misses are kept in the file; most are forms this crate
  does not read yet (see Limits).

`cargo test --test corpora -- --nocapture` prints the rates and every miss.
The corpora are kept in [targa-testdata](https://github.com/targaxyz/targa-testdata), which holds the same files for every port of the tools; `tests/` carries a byte-for-byte copy.

## Options

```rust
use targa_links::{findings_with, Confidence, FindOptions};

let options = FindOptions::new()
    .allow("myapp.example")            // the platform's own host, with its subdomains
    .min_confidence(Confidence::Medium)
    .disguised(true)                   // the default
    .mentions(false);                  // the default
let found = findings_with("help.myapp.example/faq and evil[.]example[.]net", &options);
assert_eq!(found.len(), 1);
assert_eq!(found[0].value, "https://evil.example.net");
```

| Option | Default | Meaning |
|---|---|---|
| `allow(host)` | none | Hosts that are your own and are never reported. An entry covers the host and every subdomain: `example.com` covers `www.example.com` and `a.b.example.com`, not `notexample.com` or `example.com.evil.example.net`. The host compared is the one a browser would open, so `https://example.com@evil.example` is still reported. `t.me` also covers `telegram.me` and `telegram.dog`. |
| `plain(bool)` | on | Links written in full, with a scheme. |
| `schemeless(bool)` | on | Links written without a scheme. |
| `disguised(bool)` | on | Defanged, spaced-out, spelled-out, fullwidth and invisible-character links. |
| `mentions(bool)` | off | @usernames as links to Telegram accounts. Turn it on when the text is a Telegram message. |
| `min_confidence(c)` | `Low` | The lowest confidence reported. |

## Link text and target: Markdown, HTML, your own format

Where a platform lets people put a link behind words, the words can lie.

```rust
use targa_links::{findings_markdown, is_deceptive, FindOptions};

// Any platform: give the words and the target.
assert!(is_deceptive("paypal.com", "https://paypa1.example/login"));
assert!(!is_deceptive("click here", "https://paypa1.example/login"));

let text = "Log in at [paypal.com](https://paypa1.example/login).";
let found = findings_markdown(text, &FindOptions::new());
assert_eq!(found[0].value, "https://paypa1.example/login");
assert!(found[0].has_reason("behind_text") && found[0].has_reason("label_mismatch"));
```

`is_deceptive(label_text, url)` is true when the words themselves show a
link and it is not the one they lead to. `findings_markdown` reads
`[words](url)` and `![alt](url)`; `findings_html` reads `<a href>`. Both
also return the links written in the rest of the text. They are readers for
message markup, not full Markdown or HTML parsers.

## Telegram in depth

For Telegram the crate reads a whole message, not only its text, and tells
Telegram's link formats apart.

```rust
use targa_links::{add_to_group_link, classify, extract};
use targa_links::{GroupLinkOptions, InlineKeyboardButton, Kind, Message, MessageEntity, Options};

let message = Message {
    text: Some("Free gift: t . me/+Secret, details here".into()),
    // "details" hides a link; offsets count UTF-16 units, as Telegram sends them.
    entities: vec![MessageEntity::text_link(27, 7, "https://evil.example")],
    reply_markup: Some(vec![vec![InlineKeyboardButton::url("Claim", "https://t.me/claim_demo_bot?start=x")]].into()),
    ..Message::default()
};

let links = extract(&message, Options::default());
let found: Vec<String> = links.iter().map(|l| format!("{} {} {}", l.source, l.kind, l.url)).collect();
assert_eq!(
    found,
    [
        "spaced invite https://t.me/+Secret",
        "hidden web https://evil.example",
        "button bot https://t.me/claim_demo_bot?start=x",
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

`extract` reads the text or caption of a message, its entities and its
inline keyboard. Each `Link` comes with a `source`:

| `Source` | Where the link was |
|---|---|
| `Text` | Shown in the text: `https://example.com`, `example.com/a`, `t.me/name`, `tg://...`. |
| `Spaced` | A Telegram link broken up so it is not clickable: "t . me/x", "t[.]me/x", "t(.)me/x", "t dot me/x", with dot look-alikes and invisible characters in between. |
| `Hidden` | Behind other words (a `text_link` entity). |
| `Mention` | An @username, or a mention of a user who has no username. |
| `Button` | An inline button: URL, login and web app buttons. |

Each link appears once per source, grouped in the order above. `find_links`
does the same for plain text, where only `Text`, `Spaced` and `Mention`
exist. `classify`, and the `kind` of every `Link`, is one of:

| `Kind` | What the link points to |
|---|---|
| `Invite` | A private group or channel invite: `t.me/+AbC…`, `t.me/joinchat/…`, `tg://join?invite=…`. |
| `Folder` | A chat folder that adds several chats at once: `t.me/addlist/…`. |
| `Bot` | A bot, from a start parameter (`?start=`, `?startgroup`) or a username ending in "bot". |
| `MiniApp` | A mini app: `?startapp`, `t.me/<bot>/<app>`, a web app button. |
| `Username` | A public user, group or channel: `t.me/name`, `name.t.me`, `tg://resolve?domain=name`. |
| `User` | A user by numeric id: `tg://user?id=…`. |
| `Message` | A message or story: `t.me/name/123`, `t.me/c/…`. |
| `Phone` | A phone number link: `t.me/+12025550123`. |
| `Proxy` | A proxy server setting: `t.me/proxy?…`, `t.me/socks?…`. |
| `Telegram` | Any other Telegram link (stickers, themes, boosts, ...). |
| `Web` | Everything else. |

The host is read as a browser reads it, so `https://t%2Eme/+x` and
`https://ｔ.ｍｅ/+x` are invites, and `https://evil.example\@t.me/x` is not a
Telegram link. A `Link` also carries the `host`, the `username` and `param`
(invite hash, folder slug or start parameter), the `label` (the words shown
instead of the link) and `deceptive`.

| Where | Option | Meaning |
|---|---|---|
| `extract`, `find_links` | `Options { mentions }` | `true` by default. `false` leaves @mentions out. |
| `add_to_group_link` | `GroupLinkOptions { rights }` | Admin rights to ask for, names from `ADMIN_RIGHTS`. |
| | `GroupLinkOptions { source }` | A tag of 1 to 64 letters, digits, "_" or "-". Once the bot is added, the group receives `/start@my_bot <source>`, so the bot learns where the add came from. |
| | `GroupLinkOptions { channel }` | Build a link for a channel: needs at least one right, takes no source. |

These functions give the same answers as the Python package
[targa-links](https://github.com/targaxyz/targa-links-py) 0.1.2 and its
[JavaScript port](https://github.com/targaxyz/targa-links-js): the tests
replay 653 recorded cases from Python (`tests/vectors.json`). What differs:
which characters are letters follows the Unicode tables of the Unicode
crates below, not those of your Python build; input is the typed `Message`
struct; `add_to_group_link` returns `Result<String, Error>` where Python
raises `ValueError`. `findings` and the rest of the cross-app API are new in
this crate and not in the Python package yet; `extract` and `find_links`
are unchanged by them.

## Limits

- It finds and labels links; it does not know whether a site or account is
  safe. You decide what to allow.
- A label is read from the link alone. `telegram_bot` from a username ending
  in "bot" is a strong hint, not proof. `instagram_profile` is any
  one-part path on instagram.com that is not a known section.
- Not read yet (the misses in `tests/disguised.json`): letters spaced one by
  one (`e x a m p l e . c o m`), links with no dot at all (`www example com`,
  `wa me 1555…`, `discord gg AbC`), "slash" as a word, `example-dot-com`,
  digits standing in for letters (`d0t`, `c0m`), a comma or bullet as the
  dot of a host that is not a known app's, `name dot online` and other
  spelled-out endings that are also words. Look-alike letters
  (`exаmple.com` with a Cyrillic "а") are reported as written, not mapped
  back; that is a look-alike tool's job.
- A bare `example.io`, `example.it` or `example.top` is low confidence,
  because "ok.io vado a casa" and "yes.it is" are sentences. With a path,
  `www.` or a digit or hyphen in the name they are medium.
- A sentence break typed without a space before a word that is also a
  common top-level domain still reads as a link when the word before is not
  on the short list of sentence enders: Portuguese "cheguei.com fome",
  Dutch "klaar.de rest komt". In code, a property chain that ends in a
  common top-level domain (`tokens.site.org`) reads as a link too.
- A spelled-out email address ("john at example dot com") is reported as
  the link `example.com`.
- Text in Chinese, Japanese, Korean or Thai often follows a link without a
  space, so a link's path ends where such writing begins:
  `https://zh.wikipedia.org/wiki/中国` is reported as
  `https://zh.wikipedia.org/wiki/`. The host may be in any script.
- A bare IP address is reported only with a scheme, a port or a path;
  `ftp://` and other schemes that are not an app's are not reported.
- Words split across messages, links inside images or QR codes, and links
  that only exist once several messages are put together are out of scope.
- `Message` mirrors the Telegram Bot API. Other shapes (TDLib, MTProto
  objects) are not supported; fill the struct yourself.
- No function panics and there is no `unsafe` code. The scanners do not
  backtrack: every read ahead is bounded or skips what it read, so the time
  taken grows in step with the size of the text. `tests/pathological.rs`
  and the fuzz targets under `fuzz/` (`cargo +nightly fuzz run findings`,
  `cargo +nightly fuzz run extract`) check both.

## How it compares

- [`linkify`](https://crates.io/crates/linkify) finds URLs and email
  addresses in plain text and gives their positions. Choose it to make the
  links in ordinary text clickable. It does not rejoin defanged or
  spaced-out links, does not say which app a link leads to, and gives no
  confidence or reasons.
- [`url`](https://crates.io/crates/url) parses one URL by the WHATWG URL
  Standard into scheme, host, path and query. Choose it when you already
  have the URL and need its parts, or need to resolve and rewrite URLs. It
  does not look for links in text.
- This crate finds links people tried to hide, gives them back as normal
  URLs with positions, labels them by app and form, and flags deceptive
  link text. It is not a general URL parser: it reads just enough of a URL
  to tell where it leads. Pass a `value` to `url` when you need its parts.

## Adding an app

The apps are rules in [`data/apps.json`](data/apps.json), embedded at
compile time. Adding an app, or a link form of an app, needs no Rust: add
an entry, add a line to the table in `tests/findings.rs`
(`apps_and_forms`), and run `cargo test`. This is a good first
contribution.

```json
{
  "app": "discord",
  "name": "Discord",
  "links": [
    { "form": "invite", "match": "discord.gg/{code}" },
    { "form": "invite", "match": "discord.com/invite/{code}" },
    { "form": "profile", "match": "discord.com/users/{handle}" },
    { "form": "web", "match": "*.discord.com/**" }
  ]
}
```

- `app`: the name in labels, lower-case letters and digits. `name` is for
  people.
- `links`: tried in order; the first that fits wins. `form` is `invite`,
  `profile`, `message`, `bot` or `web`.
- `match`: the link as it looks, without `https://`.
  - The host comes first. `*.zoom.us` also fits every subdomain; a leading
    `www.` in a link is always ignored.
  - Path parts are compared without regard to case. `{handle}` or `{code}`
    fits one part and keeps it as `handle_or_code` (the two names mean the
    same to the matcher; pick the one that reads right). `*` fits any one
    part. `**` at the end fits whatever is left, also nothing. Without
    `**`, the link must have exactly these parts.
  - `?key={handle}` needs that query key and keeps its value; `?key` only
    needs the key; `?{handle}` keeps the whole query.
  - `#p/{handle}` reads the fragment the same way as a path; a `{…}` at its
    end keeps the rest of the fragment.
  - `whatsapp://send?phone={handle}` is a link with the app's own scheme;
    `skype:{handle}` one without slashes. A scheme named here is also found
    in plain text.
- `not`: values the kept part must not have, for paths that are sections of
  a site rather than accounts (`instagram.com/explore`).
- Telegram's entry has `"builtin": true` and only names its hosts: its links
  are read by `classify`.

A host named in a rule counts as a known app host: a link to it is high
confidence, also when spaced out.

[`data/hosts.json`](data/hosts.json) holds the lists the scanner uses:
`shorteners`, `common_tlds` (medium confidence without a scheme),
`word_tlds` (endings that are everyday words: low confidence on their own),
`code_tlds` (endings that are file types or common names in code: not
reported on their own), `code_names`, `sentence_words`, `product_names` and
`dot_word_stoplist`. Both files carry a `version` that changes when the
format does.

## Dependencies

- [`targa-finding`](https://github.com/targaxyz/targa-rs): the result type
  shared by the Targa tools. No dependencies of its own.
- [`unicode-normalization`](https://crates.io/crates/unicode-normalization):
  NFKC, to fold a host such as "ｔ.ｍｅ" to "t.me" as a browser does.
- [`unicode-properties`](https://crates.io/crates/unicode-properties):
  whether a character is a letter or a number in any script, for domain
  names such as "пример.рф" and for word boundaries. The standard library's
  `char::is_alphanumeric` also counts combining marks and would give other
  answers than the Python package.
- [`serde`](https://crates.io/crates/serde), optional, behind the `serde`
  feature.

No regular expression engine, no JSON or TOML parser and no punycode
decoder: the scanners and the reader for the data files are written by
hand, and the bundled list of top-level domains holds internationalized
names in both forms ("xn--p1ai" and "рф").

Minimum supported Rust version: 1.71.

## How the data is updated

`src/tlds.json` is IANA's
[list of top-level domains](https://data.iana.org/TLD/tlds-alpha-by-domain.txt),
embedded at compile time. `python3 scripts/update_tlds.py` downloads the
current list and rewrites the file in the format the Python package uses;
its `source` field records IANA's version line. Telegram's link formats
follow its [deep link documentation](https://core.telegram.org/api/links).
`data/apps.json` and `data/hosts.json` are edited by hand. `tests/vectors.json`
is a copy of the JavaScript port's `test/vectors.json`, recorded from the
Python package by that port's `scripts/make-vectors.py`.
`python3 scripts/fuzz_seed.py` seeds the fuzzer with the two test corpora.

## Licence

MIT, see [LICENSE](LICENSE).

Built and used by Targa (https://targa.dev)
