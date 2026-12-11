//! The plain-text entry point for any platform: `findings`, `app_links`,
//! `app_link`, the options, and the Markdown and HTML readers.

use targa_links::{
    app_link, app_links, findings, findings_html, findings_markdown, findings_with, is_deceptive, Confidence,
    FindOptions, Finding, FindingKind, Form, Kind,
};

/// Label, value and the text the span covers, for each finding.
fn seen<'a>(text: &'a str, found: &'a [Finding]) -> Vec<(&'a str, &'a str, &'a str)> {
    found
        .iter()
        .map(|f| {
            let covered = f.span.unwrap().slice(text).expect("span fits the text");
            (f.label.as_str(), f.value.as_str(), covered)
        })
        .collect()
}

fn one(text: &str) -> Finding {
    let mut found = findings(text);
    assert_eq!(found.len(), 1, "{text:?} -> {found:?}");
    found.remove(0)
}

fn codes(finding: &Finding) -> Vec<&str> {
    finding.reasons.iter().map(|reason| reason.code.as_str()).collect()
}

#[test]
fn spans_are_bytes_of_the_original_text() {
    let text = "Привет 😀 пиши: t . me / +AbC-dEf, или ｗａ．ｍｅ/12025550123 — «exa\u{200b}mple.com/ü» 加群discord.gg/AbC进群";
    let found = findings(text);
    assert_eq!(
        seen(text, &found),
        [
            ("telegram_invite", "https://t.me/+AbC-dEf", "t . me / +AbC-dEf"),
            (
                "whatsapp_message",
                "https://wa.me/12025550123",
                "ｗａ．ｍｅ/12025550123"
            ),
            ("web", "https://example.com/ü", "exa\u{200b}mple.com/ü"),
            ("discord_invite", "https://discord.gg/AbC", "discord.gg/AbC"),
        ]
    );
    for finding in &found {
        assert_eq!(finding.kind, FindingKind::Link);
        let span = finding.span.unwrap();
        // The same range in characters and in UTF-16 units is there too.
        assert!(span.chars(text).is_some() && span.utf16(text).is_some());
    }
}

#[test]
fn every_way_of_writing_has_its_reason() {
    let cases: [(&str, &str, &[&str]); 22] = [
        ("https://example.com/a", "https://example.com/a", &["plain"]),
        ("example.com/a", "https://example.com/a", &["no_scheme"]),
        ("hxxp://example.com", "http://example.com", &["defanged"]),
        ("hxxps://example[.]com/x", "https://example.com/x", &["defanged"]),
        ("example[.]com", "https://example.com", &["no_scheme", "defanged"]),
        ("example(.)com", "https://example.com", &["no_scheme", "defanged"]),
        ("example{.}com", "https://example.com", &["no_scheme", "defanged"]),
        ("example[dot]com", "https://example.com", &["no_scheme", "defanged"]),
        (
            "example (dot) com",
            "https://example.com",
            &["no_scheme", "defanged", "spaced"],
        ),
        ("https : // example . com", "https://example.com", &["spaced"]),
        ("t . me / some_name", "https://t.me/some_name", &["no_scheme", "spaced"]),
        (
            "wa . me/12025550123",
            "https://wa.me/12025550123",
            &["no_scheme", "spaced"],
        ),
        ("example dot com", "https://example.com", &["no_scheme", "dot_as_word"]),
        (
            "t,me/some_name",
            "https://t.me/some_name",
            &["no_scheme", "dot_lookalike"],
        ),
        (
            "ｅｘａｍｐｌｅ．ｃｏｍ",
            "https://example.com",
            &["no_scheme", "fullwidth"],
        ),
        ("example。com", "https://example.com", &["no_scheme", "fullwidth"]),
        (
            "exam\u{200b}ple\u{2060}.com",
            "https://example.com",
            &["no_scheme", "invisible_characters"],
        ),
        (
            "https://exam\u{200b}ple.com/x",
            "https://example.com/x",
            &["invisible_characters"],
        ),
        (
            "http://xn--e1afmkfd.xn--p1ai/",
            "http://xn--e1afmkfd.xn--p1ai/",
            &["plain", "punycode_host"],
        ),
        ("http://203.0.113.7/a", "http://203.0.113.7/a", &["plain", "ip_host"]),
        (
            "https://paypal.com@evil.example/",
            "https://paypal.com@evil.example/",
            &["plain", "credentials_in_url"],
        ),
        ("bit.ly/3AbC", "https://bit.ly/3AbC", &["no_scheme", "shortener"]),
    ];
    for (text, value, reasons) in cases {
        let finding = one(text);
        assert_eq!(finding.value, value, "{text:?}");
        assert_eq!(codes(&finding), reasons, "{text:?}");
        assert_eq!(finding.span.unwrap().slice(text), Some(text), "{text:?}");
        assert!(finding.confidence >= Confidence::Medium, "{text:?}");
        // Each reason comes with one plain sentence.
        assert!(finding
            .reasons
            .iter()
            .all(|r| r.detail.ends_with('.') && r.detail.len() > 20));
    }
}

#[test]
fn dot_com_needs_a_reason_to_be_a_link() {
    // The rule, both ways. "dot" as a bare word is a link only when the
    // text around it says so.
    let links = [
        (
            "visit getrichdemo dot com today",
            "https://getrichdemo.com",
            Confidence::Medium,
        ),
        ("cheap-pills dot net", "https://cheap-pills.net", Confidence::Medium),
        ("www dot example dot org", "https://www.example.org", Confidence::Medium),
        (
            "mail dot example dot com",
            "https://mail.example.com",
            Confidence::Medium,
        ),
        ("example dot it/login", "https://example.it/login", Confidence::Low),
        ("example dot com/login", "https://example.com/login", Confidence::Medium),
        ("t dot me/some_name", "https://t.me/some_name", Confidence::High),
        ("https://example dot com", "https://example.com", Confidence::High),
        ("example DOT com", "https://example.com", Confidence::Medium),
        ("example точка com", "https://example.com", Confidence::Medium),
        ("example dot org", "https://example.org", Confidence::Low),
    ];
    for (text, value, confidence) in links {
        let finding = one(text);
        assert_eq!(
            (finding.value.as_str(), finding.confidence),
            (value, confidence),
            "{text:?}"
        );
        assert!(finding.has_reason("dot_as_word"));
    }
    let not_links = [
        "polka dot com…",
        "polka dot com",
        "a polka dot company",
        "the dot com bubble",
        "a dot com startup",
        "connect the dot me and you",
        "example dot it",
        "this dot that",
        "polka dot online",
        "one dot two dot three",
        "2000 dot com",
        "exampledot com",
        "example dotcom",
    ];
    for text in not_links {
        assert_eq!(findings(text), [], "{text:?}");
    }
}

#[test]
fn spaced_dots_need_a_reason_too() {
    let links = [
        ("example . com/login", Confidence::Medium),
        ("www . example . it", Confidence::Medium),
        ("pay . example . com", Confidence::Medium),
        ("bit . ly / 3AbC", Confidence::High),
        ("discord . gg / AbCdEf", Confidence::High),
        ("example .com", Confidence::Low),
        ("example. com", Confidence::Low),
        ("example . com", Confidence::Low),
    ];
    for (text, confidence) in links {
        let finding = one(text);
        assert_eq!(finding.confidence, confidence, "{text:?}");
        assert!(finding.has_reason("spaced"), "{text:?}");
        assert_eq!(finding.span.unwrap().slice(text), Some(text));
    }
    let not_links = [
        "I went home . it was late",
        "Thanks. It was good.",
        "Well . That happened .",
        "t . me",
        "wait . me too",
        "yes . no . maybe",
        "The End . Com",
    ];
    for text in not_links {
        assert_eq!(findings(text), [], "{text:?}");
    }
    // A plain link after a sentence is not glued to the sentence.
    assert_eq!(one("see e.g. example.com").value, "https://example.com");
    assert_eq!(one("Hi dear, t.me/some_name").value, "https://t.me/some_name");
    assert_eq!(one("done. example.com/a is up").value, "https://example.com/a");
}

#[test]
fn honest_text_is_not_a_link() {
    let texts = [
        // File names whose ending is also a top-level domain.
        "report.pdf main.rs index.js README.md setup.py build.sh photos.zip clip.mov logo.ai",
        // Decimals and versions.
        "3.14 v1.2.3 2.0.1 10.15.7 $9.99 192.168.1.1 10.0.0.0/8 31.12.2026",
        // A space missing after a full stop.
        "end.Start ok.thanks That's the end.Start again. Stop.Now. Hello.World",
        // Abbreviations.
        "e.g. i.e. a.m. p.m. 9 a.m.to 5 p.m. U.S. Ph.D. e.g.it",
        // Email addresses are left to the contacts tool.
        "a@example.com john.doe@example.com first.last@example.ltd.uk",
        // Usernames with dots.
        "john.doe @mary.jane99 jane_doe.92",
        // Code.
        "logger.info(x) user.name df.to_csv Time.now this.data.items i18n.CODES obj.call(this)",
        // Product names that are not domains.
        "Node.js Vue.js Three.js",
    ];
    for text in texts {
        assert_eq!(findings(text), [], "{text:?}");
    }
    // Reported as a hint only: product names that are domains too, endings
    // that are also ordinary words, and code.
    for (text, reason) in [
        ("asp.net", "product_name"),
        ("socket.io", "product_name"),
        ("yes.no", "missing_space"),
        ("ok.com", "missing_space"),
        ("great.fast", "missing_space"),
        ("casa.no", "uncommon_tld"),
        ("main.cc", "uncommon_tld"),
        ("self.de", "code_name"),
        ("x.com", "code_name"),
    ] {
        let finding = one(text);
        assert_eq!(finding.confidence, Confidence::Low, "{text:?}");
        assert!(finding.has_reason(reason), "{text:?} {:?}", codes(&finding));
    }
}

#[test]
fn confidence() {
    let cases = [
        // An explicit scheme or a known app host: high.
        ("https://anything.example/x", Confidence::High),
        ("tg://resolve?domain=some_name", Confidence::High),
        ("whatsapp://send?phone=12025550123", Confidence::High),
        ("t.me/some_name", Confidence::High),
        ("discord.gg", Confidence::High),
        ("example[.]top", Confidence::High),
        // No scheme, a common top-level domain: medium.
        ("example.com", Confidence::Medium),
        ("example.co.uk", Confidence::Medium),
        ("shop.example.com.au", Confidence::Medium),
        ("EXAMPLE.COM", Confidence::Medium),
        ("пример.рф", Confidence::Medium),
        // No scheme, another ending, with something that says link: medium.
        ("example.top/reg", Confidence::Medium),
        ("www.example.top", Confidence::Medium),
        ("bonus777.top", Confidence::Medium),
        ("win-big.live", Confidence::Medium),
        ("203.0.113.7:8080/panel", Confidence::Medium),
        // Ambiguous: low.
        ("example.top", Confidence::Low),
        ("example.io", Confidence::Low),
        ("example.it", Confidence::Low),
        ("docs.rs/serde", Confidence::Low),
    ];
    for (text, confidence) in cases {
        assert_eq!(one(text).confidence, confidence, "{text:?}");
    }
    // Not reported at all.
    for text in [
        "main.rs",
        "Rome.Net",
        "example.COM",
        "203.0.113.7",
        "localhost:8080",
        "foo.invalid",
    ] {
        assert_eq!(findings(text), [], "{text:?}");
    }
}

#[test]
fn links_end_where_the_sentence_goes_on() {
    let cases = [
        ("(see example.com/a_(b))", "https://example.com/a_(b)"),
        ("Is it example.com?", "https://example.com"),
        ("example.com/path, then", "https://example.com/path"),
        ("\"example.com/x\"", "https://example.com/x"),
        ("<https://example.com/x>", "https://example.com/x"),
        ("`example.com/x`", "https://example.com/x"),
        ("**example.com/x**", "https://example.com/x"),
        ("[example.com/a](https://example.com/a)", "https://example.com/a"),
        ("请访问example.com获取奖励", "https://example.com"),
        ("加群t.me/+AbCdEf进群", "https://t.me/+AbCdEf"),
        ("example.com。", "https://example.com"),
        ("example.com:8080/x.", "https://example.com:8080/x"),
        ("https://example.com/a?b=c#d!", "https://example.com/a?b=c#d"),
    ];
    for (text, value) in cases {
        assert_eq!(findings(text)[0].value, value, "{text:?}");
    }
}

#[test]
fn apps_and_forms() {
    let cases = [
        ("https://chat.whatsapp.com/AbC123", "whatsapp_invite", Some("AbC123")),
        ("https://wa.me/12025550123", "whatsapp_message", Some("12025550123")),
        (
            "https://api.whatsapp.com/send?phone=12025550123",
            "whatsapp_message",
            Some("12025550123"),
        ),
        (
            "whatsapp://send?phone=12025550123",
            "whatsapp_message",
            Some("12025550123"),
        ),
        (
            "https://whatsapp.com/channel/0029VaAbC",
            "whatsapp_invite",
            Some("0029VaAbC"),
        ),
        ("https://t.me/+AbCdEf", "telegram_invite", Some("AbCdEf")),
        ("https://t.me/addlist/AbCdEf", "telegram_invite", Some("AbCdEf")),
        ("https://t.me/some_name", "telegram_profile", Some("some_name")),
        ("https://t.me/some_bot?start=x", "telegram_bot", Some("some_bot")),
        ("https://t.me/some_bot/app", "telegram_bot", Some("some_bot")),
        ("https://t.me/+12025550123", "telegram_message", Some("12025550123")),
        ("https://t.me/some_name/123", "telegram_web", Some("some_name")),
        ("tg://join?invite=AbCdEf", "telegram_invite", Some("AbCdEf")),
        ("https://discord.gg/AbCdEf", "discord_invite", Some("AbCdEf")),
        ("https://discord.com/invite/AbCdEf", "discord_invite", Some("AbCdEf")),
        ("https://discordapp.com/invite/AbCdEf", "discord_invite", Some("AbCdEf")),
        (
            "https://discord.com/users/1234567890",
            "discord_profile",
            Some("1234567890"),
        ),
        (
            "https://signal.me/#p/+12025550123",
            "signal_message",
            Some("+12025550123"),
        ),
        ("https://signal.group/#CjQKIAbc", "signal_invite", Some("CjQKIAbc")),
        ("sgnl://signal.group/#CjQKIAbc", "signal_invite", Some("CjQKIAbc")),
        ("https://line.me/ti/p/~someid", "line_profile", Some("~someid")),
        ("https://line.me/R/ti/g/AbCdEf", "line_invite", Some("AbCdEf")),
        ("https://lin.ee/AbCdEf", "line_profile", Some("AbCdEf")),
        ("https://m.me/some.user", "messenger_message", Some("some.user")),
        (
            "https://www.messenger.com/t/1234567890",
            "messenger_message",
            Some("1234567890"),
        ),
        (
            "https://www.instagram.com/some.user/",
            "instagram_profile",
            Some("some.user"),
        ),
        ("https://ig.me/m/some.user", "instagram_message", Some("some.user")),
        ("weixin://dl/chat?wxid_abc", "wechat_message", Some("wxid_abc")),
        ("https://u.wechat.com/AbCdEf", "wechat_profile", Some("AbCdEf")),
        ("https://weixin.qq.com/r/AbCdEf", "wechat_profile", Some("AbCdEf")),
        (
            "https://www.snapchat.com/add/someuser",
            "snapchat_profile",
            Some("someuser"),
        ),
        ("https://t.snapchat.com/AbCdEf", "snapchat_profile", Some("AbCdEf")),
        (
            "viber://chat?number=%2B12025550123",
            "viber_message",
            Some("%2B12025550123"),
        ),
        ("viber://pa?chatURI=shopbot", "viber_bot", Some("shopbot")),
        ("https://invite.viber.com/?g2=AQAbc", "viber_invite", Some("AQAbc")),
        ("https://join.skype.com/AbCdEf", "skype_invite", Some("AbCdEf")),
        ("skype:some.user?chat", "skype_message", Some("some.user")),
        (
            "https://us02web.zoom.us/j/81234567890?pwd=x",
            "zoom_invite",
            Some("81234567890"),
        ),
        (
            "https://meet.google.com/abc-defg-hij",
            "meet_invite",
            Some("abc-defg-hij"),
        ),
        (
            "https://teams.live.com/meet/9312345678901",
            "teams_invite",
            Some("9312345678901"),
        ),
        (
            "https://join.slack.com/t/team/shared_invite/zt-abc",
            "slack_invite",
            Some("zt-abc"),
        ),
        ("https://open.kakao.com/o/gAbCdEf", "kakaotalk_invite", Some("gAbCdEf")),
        ("https://threema.id/ABCD1234", "threema_message", Some("ABCD1234")),
        ("https://wpa.qq.com/msgrd?v=3&uin=123456", "qq_message", Some("123456")),
        ("https://vk.me/join/AbCdEf", "vk_invite", Some("AbCdEf")),
        ("https://discord.com/channels/1/2/3", "discord_web", None),
        ("https://example.com/invite/AbC", "web", None),
    ];
    for (url, label, kept) in cases {
        let link = app_link(url);
        assert_eq!(link.label(), label, "{url}");
        assert_eq!(link.handle_or_code.as_deref(), kept, "{url}");
        // Found in a sentence, it is labelled the same and is sure.
        let text = format!("write to {url} now");
        let found = app_links(&text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!((found[0].label().as_str(), found[0].url.as_str()), (label, url));
        assert_eq!(found[0].confidence, Confidence::High);
        assert_eq!(found[0].span.unwrap().slice(&text), Some(url));
    }
    // A Telegram link keeps the kind `classify` gives it.
    let link = app_link("t.me/addlist/AbC");
    assert_eq!((link.form, link.telegram), (Form::Invite, Some(Kind::Folder)));
    assert_eq!(app_link("https://example.com").telegram, None);
}

#[test]
fn allow_list() {
    let options = FindOptions::new()
        .allow("Example.com")
        .allow("*.myapp.example")
        .allow("");
    let hidden = [
        "example.com",
        "https://www.example.com/x",
        "hxxps://a.b.example[.]com/x",
        "EXAMPLE . COM / x",
        "https://help.myapp.example",
        "myapp.example/a",
    ];
    for text in hidden {
        assert_eq!(findings_with(text, &options), [], "{text:?}");
    }
    let shown = [
        "notexample.com",
        "example.com.evil.example.net",
        "https://example.com@evil.example/",
        "https://evil.example/example.com",
        "example.org",
    ];
    for text in shown {
        assert_eq!(findings_with(text, &options).len(), 1, "{text:?}");
    }
    // A platform that is itself a chat app allows its own links.
    let own = FindOptions::new().allow("t.me").mentions(true);
    assert_eq!(findings_with("t . me/some_name @some_name telegram.me/x", &own), []);
    assert_eq!(findings_with("wa.me/12025550123", &own).len(), 1);
}

#[test]
fn switches() {
    let text = "https://a.example b.example.com c[.]example[.]com @some_name";
    let values =
        |options: FindOptions| -> Vec<String> { findings_with(text, &options).into_iter().map(|f| f.value).collect() };
    let all = ["https://a.example", "https://b.example.com", "https://c.example.com"];
    assert_eq!(values(FindOptions::new()), all);
    assert_eq!(values(FindOptions::new().plain(false)), all[1..]);
    assert_eq!(values(FindOptions::new().schemeless(false)), [all[0], all[2]]);
    assert_eq!(values(FindOptions::new().disguised(false)), all[..2]);
    assert_eq!(
        values(FindOptions::new().mentions(true)).last().unwrap(),
        "https://t.me/some_name"
    );
    assert_eq!(
        values(FindOptions::new().min_confidence(Confidence::High)),
        [all[0], all[2]]
    );
    assert_eq!(
        values(FindOptions::new().plain(false).schemeless(false).disguised(false)),
        [""; 0]
    );
}

#[test]
fn deceptive_labels() {
    assert!(is_deceptive("telegram.org", "https://telegrarn.org/login"));
    assert!(is_deceptive("https://t.me/durov", "https://t.me/durov_bot"));
    assert!(!is_deceptive("t.me/durov", "https://telegram.me/Durov"));
    assert!(!is_deceptive("Example.com", "https://www.example.com/a?b"));
    assert!(!is_deceptive("our website", "https://example.com"));
    assert!(!is_deceptive("", ""));
}

#[test]
fn markdown() {
    let text = "É [bank.com](https://203.0.113.7/login \"title\") and ![logo](cdn.example.net/l.png), \
                [docs](/docs/intro) [mail](mailto:a@example.com) [top](#top) then t[.]me/+AbC [x](hxxp://c[.]example[.]com)";
    let found = findings_markdown(text, &FindOptions::new());
    assert_eq!(
        seen(text, &found),
        [
            (
                "web",
                "https://203.0.113.7/login",
                "[bank.com](https://203.0.113.7/login \"title\")"
            ),
            ("web", "https://cdn.example.net/l.png", "![logo](cdn.example.net/l.png)"),
            ("telegram_invite", "https://t.me/+AbC", "t[.]me/+AbC"),
            ("web", "http://c.example.com", "[x](hxxp://c[.]example[.]com)"),
        ]
    );
    assert_eq!(codes(&found[0]), ["plain", "ip_host", "behind_text", "label_mismatch"]);
    assert_eq!(codes(&found[1]), ["no_scheme", "behind_text"]);
    assert_eq!(codes(&found[3]), ["defanged", "behind_text"]);
    assert!(found.iter().all(|f| f.confidence == Confidence::High));
    // The allow list and the switches hold for targets too.
    let options = FindOptions::new().allow("example.net").disguised(false);
    assert_eq!(findings_markdown(text, &options).len(), 1);
}

#[test]
fn html() {
    let text = "<p>Öffne <a class=\"b\" href=\"https://chat.whatsapp.com/AbC?x=1&amp;y=2\"><b>discord.gg/real</b></a>, \
                <a href='#top'>top</a>, <A HREF=example.org>Example.org</A> or <img src=\"https://cdn.example.net/a.png\"></p>";
    let found = findings_html(text, &FindOptions::new());
    assert_eq!(
        seen(text, &found),
        [
            (
                "whatsapp_invite",
                "https://chat.whatsapp.com/AbC?x=1&y=2",
                "<a class=\"b\" href=\"https://chat.whatsapp.com/AbC?x=1&amp;y=2\"><b>discord.gg/real</b></a>"
            ),
            ("web", "https://example.org", "<A HREF=example.org>Example.org</A>"),
            ("web", "https://cdn.example.net/a.png", "https://cdn.example.net/a.png"),
        ]
    );
    assert!(found[0].has_reason("label_mismatch") && found[0].has_reason("behind_text"));
    assert!(!found[1].has_reason("label_mismatch"));
}

#[test]
fn nothing_in_nothing() {
    for text in [
        "",
        " ",
        ".",
        "...",
        "\u{200b}",
        "://",
        "https://",
        "http:// x",
        "a.",
        ".com",
        "@",
        "[.]",
    ] {
        assert_eq!(findings(text), [], "{text:?}");
        assert_eq!(findings_markdown(text, &FindOptions::new()), []);
        assert_eq!(findings_html(text, &FindOptions::new()), []);
    }
}

#[cfg(feature = "serde")]
#[test]
fn findings_and_app_links_as_json() {
    let text = "t . me/+AbC";
    let finding = serde_json::to_value(&findings(text)[0]).unwrap();
    assert_eq!(
        finding,
        serde_json::json!({
            "kind": "link",
            "label": "telegram_invite",
            "value": "https://t.me/+AbC",
            "span": {"start": 0, "end": 11},
            "confidence": "high",
            "reasons": [
                {"code": "no_scheme", "detail": "The link is written without \"http://\" or \"https://\"."},
                {"code": "spaced", "detail": "The link is broken up with spaces, so apps do not make it clickable."},
            ],
        })
    );
    let link = serde_json::to_value(&app_links(text)[0]).unwrap();
    assert_eq!(link["app"], "telegram");
    assert_eq!(link["form"], "invite");
    assert_eq!(link["telegram"], "invite");
    assert_eq!(link["handle_or_code"], "AbC");
    let back: targa_links::AppLink = serde_json::from_value(link).unwrap();
    assert_eq!(back, app_links(text)[0]);
}
