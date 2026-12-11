//! The Python package's unit tests (tests/test_links.py), ported one for one.

use targa_links::{
    add_to_group_link, classify, extract, find_links, Error, GroupLinkOptions, InlineKeyboardButton, Kind, Link,
    Message, MessageEntity, Options, Source, ADMIN_RIGHTS, KINDS, SOURCES,
};

fn find(text: &str) -> Vec<Link> {
    find_links(text, Options::default())
}

fn read(message: &Message) -> Vec<Link> {
    extract(message, Options::default())
}

/// The UTF-16 offset of `needle` in `text`.
fn offset(text: &str, needle: &str) -> usize {
    text[..text.find(needle).unwrap()].encode_utf16().count()
}

fn one_button(url: &str) -> Message {
    Message {
        text: Some("Join".into()),
        reply_markup: Some(vec![vec![InlineKeyboardButton::url("t.me/durov", url)]].into()),
        ..Message::default()
    }
}

#[test]
fn classify_kinds() {
    let cases = [
        ("t.me/+AbCdEf123", Kind::Invite),
        ("https://t.me/joinchat/XyZ", Kind::Invite),
        ("tg://join?invite=abc", Kind::Invite),
        ("t.me/addlist/abc", Kind::Folder),
        ("tg://addlist?slug=abc", Kind::Folder),
        ("t.me/some_bot?start=ref1", Kind::Bot),
        ("t.me/somebot", Kind::Bot),
        ("t.me/my_bot?startgroup&admin=delete_messages", Kind::Bot),
        ("tg://resolve?domain=x_bot&start=1", Kind::Bot),
        ("t.me/wallet/start?startapp=x", Kind::MiniApp),
        ("t.me/app_bot?startapp", Kind::MiniApp),
        ("tg://resolve?domain=app_bot&appname=game", Kind::MiniApp),
        ("t.me/durov", Kind::Username),
        ("telegram.me/durov", Kind::Username),
        ("telegram.dog/durov", Kind::Username),
        ("durov.t.me", Kind::Username),
        ("https://www.t.me/durov", Kind::Username),
        ("t.me/s/durov", Kind::Username),
        ("tg:resolve?domain=durov", Kind::Username),
        ("tg://user?id=42", Kind::User),
        ("t.me/durov/123", Kind::Message),
        ("t.me/durov/s/5", Kind::Message),
        ("t.me/c/123/45", Kind::Message),
        ("tg://privatepost?channel=1&post=2", Kind::Message),
        ("t.me/+12025550123", Kind::Phone),
        ("tg://resolve?phone=12025550123", Kind::Phone),
        ("t.me/proxy?server=1.2.3.4&port=443", Kind::Proxy),
        ("t.me/socks?server=1.2.3.4", Kind::Proxy),
        ("t.me/addstickers/pack", Kind::Telegram),
        ("t.me/$invoice", Kind::Telegram),
        ("t.me", Kind::Telegram),
        ("https://telegram.org", Kind::Web),
        ("https://example.com/t.me/durov", Kind::Web),
        ("https://t.me.example.com/durov", Kind::Web),
        ("mailto:a@example.com", Kind::Web),
    ];
    for (url, kind) in cases {
        assert_eq!(classify(url), kind, "{url}");
    }
}

#[test]
fn find_links_in_plain_text() {
    let links = find("Visit example.com/a, then t.me/durov (or https://x.com/p).");
    let urls: Vec<_> = links.iter().map(|link| link.url.as_str()).collect();
    assert_eq!(urls, ["https://example.com/a", "https://t.me/durov", "https://x.com/p"]);
    assert!(links.iter().all(|link| link.source == Source::Text));
}

#[test]
fn not_links() {
    for text in [
        "file.txt",
        "v1.2.3",
        "e.g. this",
        "a@example.com",
        "user@example.com",
        "3.14",
    ] {
        assert!(find(text).iter().all(|link| link.source != Source::Text), "{text}");
    }
}

#[test]
fn unicode_domain() {
    let hosts: Vec<_> = find("сайт пример.рф").into_iter().map(|link| link.host).collect();
    assert_eq!(hosts, ["пример.рф"]);
}

#[test]
fn spaced_telegram_links() {
    let texts = [
        "t . me/scam_demo_bot",
        "t[.]me/scam_demo_bot",
        "t(.)me/scam_demo_bot",
        "t dot me/scam_demo_bot",
        "t\u{200b}.me/scam_demo_bot",
        "t\u{2024}me / scam_demo_bot",
        "TELEGRAM . ME/scam_demo_bot",
    ];
    for text in texts {
        let links = find(text);
        let got: Vec<_> = links.iter().map(|l| (l.url.as_str(), l.source, l.kind)).collect();
        assert_eq!(
            got,
            [("https://t.me/scam_demo_bot", Source::Spaced, Kind::Bot)],
            "{text:?}"
        );
    }
}

#[test]
fn spaced_invite() {
    let links = find("join t . me/+AbCdEf");
    assert_eq!(links.len(), 1);
    let link = &links[0];
    assert_eq!(
        (link.kind, link.param.as_deref(), link.source),
        (Kind::Invite, Some("AbCdEf"), Source::Spaced)
    );
}

#[test]
fn mentions() {
    let links = find("DM @helpdesk_bot or @durov, not a@example.com or @abc");
    let got: Vec<_> = links.iter().map(|l| (l.username.as_deref(), l.kind)).collect();
    assert_eq!(
        got,
        [(Some("helpdesk_bot"), Kind::Bot), (Some("durov"), Kind::Username)]
    );
    assert!(find_links("DM @durov", Options { mentions: false }).is_empty());
}

#[test]
fn extract_every_source() {
    let text = "Free gift t . me/+Secret, details here, write @gift_demo_bot or visit example.org";
    let message = Message {
        text: Some(text.into()),
        entities: vec![
            MessageEntity::text_link(offset(text, "details"), 7, "https://evil.example/p"),
            MessageEntity::new("mention", offset(text, "@gift_demo_bot"), 14),
            MessageEntity::new("url", offset(text, "example.org"), 11),
        ],
        reply_markup: Some(
            vec![
                vec![InlineKeyboardButton::url(
                    "Claim",
                    "https://t.me/claim_demo_bot?start=x",
                )],
                vec![
                    InlineKeyboardButton::web_app("Open", "https://app.example"),
                    InlineKeyboardButton::login_url("Log in", "https://login.example"),
                ],
                // A callback button: no link.
                vec![InlineKeyboardButton {
                    text: Some("Callback".into()),
                    ..InlineKeyboardButton::default()
                }],
            ]
            .into(),
        ),
        ..Message::default()
    };
    let links = read(&message);
    let got: Vec<_> = links
        .iter()
        .map(|l| (l.source, l.kind, l.url.as_str(), l.label.as_deref()))
        .collect();
    assert_eq!(
        got,
        [
            (Source::Text, Kind::Web, "https://example.org", None),
            (Source::Spaced, Kind::Invite, "https://t.me/+Secret", None),
            (Source::Hidden, Kind::Web, "https://evil.example/p", Some("details")),
            (Source::Mention, Kind::Bot, "https://t.me/gift_demo_bot", None),
            (
                Source::Button,
                Kind::Bot,
                "https://t.me/claim_demo_bot?start=x",
                Some("Claim")
            ),
            (Source::Button, Kind::MiniApp, "https://app.example", Some("Open")),
            (Source::Button, Kind::Web, "https://login.example", Some("Log in")),
        ]
    );
}

#[test]
fn caption() {
    let message = Message {
        caption: Some("see t.me/durov".into()),
        caption_entities: vec![MessageEntity::new("url", 4, 10)],
        ..Message::default()
    };
    let links = read(&message);
    let got: Vec<_> = links.iter().map(|l| (l.url.as_str(), l.source)).collect();
    assert_eq!(got, [("https://t.me/durov", Source::Text)]);
}

#[test]
fn deceptive_hidden_link() {
    let message = Message {
        text: Some("Log in at telegram.org".into()),
        entities: vec![MessageEntity::text_link(10, 12, "https://telegrarn.org/login")],
        ..Message::default()
    };
    let links = read(&message);
    assert_eq!(links.len(), 1);
    assert!(links[0].deceptive);
    assert_eq!(links[0].label.as_deref(), Some("telegram.org"));
    assert_eq!(links[0].source, Source::Hidden);
}

#[test]
fn honest_hidden_link() {
    let message = Message {
        text: Some("Our site telegram.org".into()),
        entities: vec![MessageEntity::text_link(9, 12, "https://www.telegram.org/")],
        ..Message::default()
    };
    assert!(!read(&message)[0].deceptive);
    let message = Message {
        text: Some("click here".into()),
        entities: vec![MessageEntity::text_link(0, 10, "https://example.com")],
        ..Message::default()
    };
    assert!(!read(&message)[0].deceptive);
}

#[test]
fn offsets_count_utf16_units() {
    let message = Message {
        text: Some("😀😀 go t.me/durov".into()),
        entities: vec![MessageEntity::text_link(5, 2, "https://example.com")],
        ..Message::default()
    };
    let links = read(&message);
    let hidden: Vec<_> = links.iter().filter(|l| l.source == Source::Hidden).collect();
    assert_eq!(hidden[0].label.as_deref(), Some("go"));
}

#[test]
fn text_mention_without_username() {
    let message = Message {
        text: Some("ask Anna".into()),
        entities: vec![MessageEntity::text_mention(4, 4, 42)],
        ..Message::default()
    };
    let links = read(&message);
    assert_eq!(links.len(), 1);
    let l = &links[0];
    assert_eq!(
        (l.url.as_str(), l.kind, l.source, l.label.as_deref()),
        ("tg://user?id=42", Kind::User, Source::Mention, Some("Anna"))
    );
}

/// Python reads objects whose entity type is an enum member printing as
/// "EntityType.TEXT_LINK"; here the same spelling is accepted in `kind`.
#[test]
fn entity_types_spelled_as_enum_members() {
    let message = Message {
        text: Some("here".into()),
        entities: vec![MessageEntity {
            url: Some("https://t.me/+abc".into()),
            ..MessageEntity::new("EntityType.TEXT_LINK", 0, 4)
        }],
        reply_markup: Some(vec![vec![InlineKeyboardButton::url("Go", "https://t.me/durov")]].into()),
        ..Message::default()
    };
    let got: Vec<_> = read(&message).iter().map(|l| (l.source, l.kind)).collect();
    assert_eq!(got, [(Source::Hidden, Kind::Invite), (Source::Button, Kind::Username)]);
}

#[test]
fn each_link_once_per_source() {
    let message = Message {
        text: Some("t.me/durov t.me/durov".into()),
        entities: vec![MessageEntity::new("url", 0, 10), MessageEntity::new("url", 11, 10)],
        ..Message::default()
    };
    assert_eq!(read(&message).len(), 1);
}

#[test]
fn empty_message() {
    assert!(read(&Message::default()).is_empty());
    assert!(read(&Message::from_text("")).is_empty());
    assert!(find("").is_empty());
}

// --- add_to_group_link -------------------------------------------------------

fn group(rights: &'static [&'static str], source: Option<&'static str>) -> GroupLinkOptions<'static> {
    GroupLinkOptions {
        rights,
        source,
        channel: false,
    }
}

#[test]
fn add_to_group() {
    assert_eq!(
        add_to_group_link(
            "@my_bot",
            &group(&["delete_messages", "restrict_members"], Some("site"))
        )
        .unwrap(),
        "https://t.me/my_bot?startgroup=site&admin=delete_messages+restrict_members"
    );
    assert_eq!(
        add_to_group_link("my_bot", &group(&[], None)).unwrap(),
        "https://t.me/my_bot?startgroup"
    );
    assert_eq!(
        add_to_group_link("my_bot", &group(&[], Some("x-1_y"))).unwrap(),
        "https://t.me/my_bot?startgroup=x-1_y"
    );
    assert_eq!(
        add_to_group_link("my_bot", &group(&["pin_messages"], None)).unwrap(),
        "https://t.me/my_bot?startgroup&admin=pin_messages"
    );
}

#[test]
fn add_to_channel() {
    let channel = |rights, source| GroupLinkOptions {
        rights,
        source,
        channel: true,
    };
    assert_eq!(
        add_to_group_link("my_bot", &channel(&["post_messages"], None)).unwrap(),
        "https://t.me/my_bot?startchannel&admin=post_messages"
    );
    assert_eq!(
        add_to_group_link("my_bot", &channel(&[], None)),
        Err(Error::ChannelNeedsRight)
    );
    assert_eq!(
        add_to_group_link("my_bot", &channel(&["post_messages"], Some("x"))),
        Err(Error::ChannelSource)
    );
}

#[test]
fn add_to_group_rejects() {
    let long = "x".repeat(65);
    assert_eq!(
        add_to_group_link("my_bot", &group(&["ban_users"], None)),
        Err(Error::UnknownRights(vec!["ban_users".into()]))
    );
    for source in ["has space", long.as_str(), ""] {
        let options = GroupLinkOptions {
            source: Some(source),
            ..Default::default()
        };
        assert_eq!(
            add_to_group_link("my_bot", &options),
            Err(Error::BadSource),
            "{source:?}"
        );
    }
}

#[test]
fn add_to_group_bad_username() {
    assert_eq!(
        add_to_group_link("not a bot", &GroupLinkOptions::default()),
        Err(Error::BadUsername("not a bot".into()))
    );
}

#[test]
fn built_link_reads_back_as_a_bot() {
    let url = add_to_group_link("my_bot", &group(&["delete_messages"], Some("site"))).unwrap();
    assert_eq!(classify(&url), Kind::Bot);
}

#[test]
fn admin_rights_are_unique() {
    let unique: std::collections::HashSet<_> = ADMIN_RIGHTS.iter().collect();
    assert_eq!((unique.len(), ADMIN_RIGHTS.len()), (17, 17));
}

#[test]
fn names_match_the_other_ports() {
    let kinds: Vec<_> = KINDS.iter().map(|k| k.as_str()).collect();
    assert_eq!(
        kinds,
        ["invite", "folder", "bot", "mini_app", "username", "user", "message", "phone", "proxy", "telegram", "web"]
    );
    let sources: Vec<_> = SOURCES.iter().map(|s| s.to_string()).collect();
    assert_eq!(sources, ["text", "spaced", "hidden", "mention", "button"]);
}

#[test]
fn hosts_read_as_a_browser_does() {
    let cases = [
        // Browsers read "\" as "/" in http(s) URLs: this opens evil.example.
        ("https://evil.example\\@t.me/durov", Kind::Web, "evil.example"),
        ("https://evil.example\\t.me/durov", Kind::Web, "evil.example"),
        // Hosts as a browser opens them: percent-decoded, fullwidth folded.
        ("https://t%2Eme/+AbCdEf", Kind::Invite, "t.me"),
        ("https://ｔ.ｍｅ/+AbCdEf", Kind::Invite, "t.me"),
        ("https://t。me/+AbCdEf", Kind::Invite, "t.me"),
        ("https://t.me。/durov", Kind::Username, "t.me"),
        // Missing or extra slashes after a special scheme still lead to the host.
        ("https:t.me/+AbCdEf", Kind::Invite, "t.me"),
        ("https:/t.me/+AbCdEf", Kind::Invite, "t.me"),
        ("https:\\\\t.me/+AbCdEf", Kind::Invite, "t.me"),
        // A backslash in the query is not a separator.
        ("https://evil.example/?x=\\@t.me", Kind::Web, "evil.example"),
        // Code points host parsing ignores, raw or percent-encoded.
        ("https://t\u{ad}.me/+AbCdEf", Kind::Invite, "t.me"),
        ("https://t\u{200b}.me/durov", Kind::Username, "t.me"),
        ("https://t\u{2060}.me/durov", Kind::Username, "t.me"),
        ("https://t\u{fe0f}.me/durov", Kind::Username, "t.me"),
        ("https://t%C2%AD.me/+AbCdEf", Kind::Invite, "t.me"),
        ("https://t%E2%80%8B.me/durov", Kind::Username, "t.me"),
        // Tab and newlines are removed anywhere in the URL.
        ("https://\tt.me/durov", Kind::Username, "t.me"),
        ("https://t.\nme/+AbCdEf", Kind::Invite, "t.me"),
        ("ht\rtps://t.me/durov", Kind::Username, "t.me"),
        ("https://t.me/+Ab\tCdEf", Kind::Invite, "t.me"),
        // A zero width joiner is not ignored: browsers refuse this host.
        ("https://t\u{200d}.me/durov", Kind::Web, "t\u{200d}.me"),
    ];
    for (url, kind, host) in cases {
        let links = read(&one_button(url));
        assert_eq!(links.len(), 1, "{url:?}");
        assert_eq!((links[0].kind, links[0].host.as_str()), (kind, host), "{url:?}");
        assert_eq!(classify(url), kind, "{url:?}");
    }
}

#[test]
fn backslash_link_with_telegram_label_is_deceptive() {
    let links = read(&one_button("https://evil.example\\@t.me/durov"));
    assert_eq!(links.len(), 1);
    assert!(links[0].deceptive);
}

#[test]
fn only_ascii_letters_count_as_ascii() {
    // "ı", "İ" and "ſ" are not "i", "I" and "s".
    for text in ["tg:ıx", "tg:İx", "httpſ://t.me/durov_x"] {
        assert!(find(text).iter().all(|link| link.source == Source::Spaced), "{text}");
    }
}

#[test]
fn spaced_links_any_case() {
    let links = find("T DOT ME/scam_demo_bot and Telegram . Dog/other_bot");
    let urls: Vec<_> = links.iter().map(|link| link.url.as_str()).collect();
    assert_eq!(urls, ["https://t.me/scam_demo_bot", "https://t.me/other_bot"]);
}

// --- beyond the Python tests: entity offsets that point nowhere ---------------

#[test]
fn bad_offsets_are_safe() {
    let text = "a😀 t.me/durov";
    for (offset, length) in [
        (0, usize::MAX),
        (usize::MAX, usize::MAX),
        (2, 1),
        (1, 1),
        (500, 3),
        (3, 0),
    ] {
        for kind in ["url", "text_link", "mention", "text_mention", "bold"] {
            let message = Message {
                text: Some(text.into()),
                entities: vec![MessageEntity {
                    kind: kind.into(),
                    offset,
                    length,
                    url: Some("https://example.com".into()),
                    user: Some(targa_links::User { id: 7 }),
                }],
                ..Message::default()
            };
            read(&message); // must not panic
        }
    }
    // Half an emoji reads as U+FFFD, as Python's decoder gives it.
    let message = Message {
        text: Some(text.into()),
        entities: vec![MessageEntity::text_link(1, 1, "https://example.com")],
        ..Message::default()
    };
    let links = read(&message);
    let hidden = links.iter().find(|l| l.source == Source::Hidden).unwrap();
    assert_eq!(hidden.label.as_deref(), Some("\u{fffd}"));
}

#[cfg(feature = "serde")]
#[test]
fn bot_api_json_reads_directly() {
    // An update's message as Telegram sends it, with fields this crate skips.
    let json = r#"{
        "message_id": 7, "date": 1765400000,
        "from": {"id": 1, "is_bot": false, "first_name": "A"},
        "chat": {"id": -100, "type": "supergroup", "title": "G"},
        "text": "Free gift: t . me/+Secret, details here",
        "entities": [{"type": "text_link", "offset": 27, "length": 7, "url": "https://evil.example"}],
        "reply_markup": {"inline_keyboard": [[
            {"text": "Claim", "url": "https://t.me/claim_demo_bot?start=x"},
            {"text": "Later", "callback_data": "later"}
        ]]}
    }"#;
    let message: Message = serde_json::from_str(json).unwrap();
    let links = read(&message);
    let got: Vec<_> = links.iter().map(|l| (l.source, l.kind, l.url.as_str())).collect();
    assert_eq!(
        got,
        [
            (Source::Spaced, Kind::Invite, "https://t.me/+Secret"),
            (Source::Hidden, Kind::Web, "https://evil.example"),
            (Source::Button, Kind::Bot, "https://t.me/claim_demo_bot?start=x"),
        ]
    );
    let first = serde_json::to_value(&links[0]).unwrap();
    assert_eq!(first["kind"], "invite");
    assert_eq!(first["source"], "spaced");
    assert_eq!(first["param"], "Secret");
    // Missing and null fields read as empty.
    let empty: Message = serde_json::from_str(r#"{"text": null, "entities": null, "reply_markup": null}"#).unwrap();
    assert_eq!(empty, Message::default());
}
