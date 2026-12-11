//! Inputs built to make a backtracking matcher slow. Every scanner here reads
//! each character a bounded number of times, so 100 kB of any of these takes
//! milliseconds, where a matcher that goes quadratic would take minutes. The
//! limit below leaves room for a slow machine and an unoptimized build.

use std::time::{Duration, Instant};

use targa_links::{classify, extract, find_links, InlineKeyboardButton, Message, MessageEntity, Options};

const SIZE: usize = 100_000;
const LIMIT: Duration = Duration::from_secs(3);

fn fill(piece: &str) -> String {
    piece.repeat(SIZE / piece.len() + 1)
}

fn inputs() -> Vec<String> {
    let mut inputs: Vec<String> = [
        // Runs of one character.
        ".",
        " ",
        "-",
        "/",
        ":",
        "@",
        "(",
        ")",
        "[",
        "]",
        "t",
        "a",
        "1",
        "%",
        "\\",
        "?",
        "#",
        "&",
        "=",
        "\u{200b}",
        "😀",
        "。",
        // Dots, separators and brackets in every mix.
        "a.",
        ".a",
        "a-",
        "a.-",
        "a.b.",
        "a..",
        "1.2.",
        "a:",
        "a:1",
        "a/",
        "(.",
        "[.",
        "[.]",
        "(.)",
        "[ . ",
        "( . ",
        "((",
        "))",
        ")]",
        "([",
        "a.b)",
        "a.b/)",
        "a.b/]",
        "a.b/(",
        "x.com/a)).,;",
        "x.com ",
        "x.com/",
        "x.com:",
        "x.com:80",
        "x.txt ",
        // Pieces of spaced-out links that never finish, or always do.
        "t . me",
        "t . me ",
        "t . me/",
        "t . me / ",
        "t . me/a",
        "t . me/a / ",
        "t . me/a / b ",
        "t.",
        "t .",
        "t [",
        "t [ .",
        "t [ . ]",
        "t ( . ) me",
        "t dot",
        "t dot ",
        "t dot me",
        "t dot me /",
        "t  dot  ",
        "telegram",
        "telegram ",
        "telegram . ",
        "telegram dot me / ",
        "t\u{200b}",
        "t\u{200b}.\u{200b}me/",
        "T . ME / +",
        "t me",
        "t,",
        "t·me/x ",
        // Schemes and mentions.
        "http://",
        "https://",
        "https://a",
        "https:// ",
        "tg:",
        "tg:a",
        "tg://",
        "tg:/",
        "ton://",
        "http",
        "@a",
        "@abcd",
        "@abcd@",
        "@abcd ",
        "a@b.c",
        // Percent signs, query strings and labels at their length limits.
        "%2",
        "%2E",
        "%ff",
        "%C2",
        "&a=b",
        "?a",
        "a=&",
    ]
    .iter()
    .map(|piece| fill(piece))
    .collect();
    let label63 = "a".repeat(63);
    let label64 = "a".repeat(64);
    inputs.push(fill(&format!("{label63}.")));
    inputs.push(fill(&format!("{label64}.")));
    inputs.push(fill(&format!("{label63}.{label64} ")));
    inputs.push(fill(&format!("@{} ", "a".repeat(32))));
    inputs.push(fill(&format!("@{} ", "a".repeat(33))));
    // One long run after a start that looks promising.
    for (head, run, tail) in [
        ("t", " ", "x"),
        ("t", " ", "dot"),
        ("t dot", " ", "x"),
        ("t . me", " ", "x"),
        ("t . me /", " ", "x"),
        ("t . me/a", " ", "/"),
        ("t . me/a /", " ", "!"),
        ("telegram", " ", "["),
        ("telegram [", " ", "."),
        ("telegram [ .", " ", "x"),
        ("https://x.com/", ")", ""),
        ("https://x.com/", "(", ")"),
        ("x.com/", "]", ""),
        ("x.com/", ".", ""),
        ("x.com:", "1", ""),
        ("a", ".a", "-"),
        ("https://", "@", "t.me"),
        ("https://", "%2E", ""),
        ("https:", "/", "t.me/x"),
        ("https:", "\\", "t.me/x"),
        ("https://t.me/x?", "&", ""),
        ("https://t.me/x?", "a=b&", "start=1"),
        ("https://t.me", "/", ""),
        ("tg://resolve?domain=", "a", ""),
        ("https://t.me/", "a", "bot"),
        ("https://", ":", ""),
        ("https://", "1", ":1"),
        ("https://", "\u{ad}", ".t.me"),
        ("https://", "ｔ。", "me/x"),
    ] {
        inputs.push(format!("{head}{}{tail}", fill(run)));
    }
    inputs
}

fn timed(what: &str, input: &str, run: impl FnOnce()) {
    let start = Instant::now();
    run();
    let took = start.elapsed();
    let shown: String = input.chars().take(24).collect();
    assert!(
        took < LIMIT,
        "{what} took {took:?} on {} bytes starting {shown:?}",
        input.len()
    );
}

#[test]
fn find_links_stays_fast() {
    for input in inputs() {
        timed("find_links", &input, || {
            find_links(&input, Options::default());
        });
    }
}

#[test]
fn classify_stays_fast() {
    for input in inputs() {
        timed("classify", &input, || {
            classify(&input);
        });
    }
}

#[test]
fn extract_stays_fast() {
    for input in inputs().into_iter().step_by(3) {
        let units = input.encode_utf16().count();
        // Labels of buttons and hidden links are read for links too.
        let message = Message {
            text: Some(input.clone()),
            entities: vec![
                MessageEntity::text_link(0, units / 2, input.clone()),
                MessageEntity::new("url", units / 4, units),
                MessageEntity::new("mention", 0, units),
                MessageEntity::text_mention(units / 3, usize::MAX, 1),
            ],
            caption: Some(input.clone()),
            reply_markup: Some(vec![vec![InlineKeyboardButton::url(input.clone(), input.clone())]].into()),
            ..Message::default()
        };
        timed("extract", &input, || {
            extract(&message, Options::default());
        });
    }
}

/// Many entities over one long text: the work must not be entities × text.
#[test]
fn many_overlapping_labels_stay_fast() {
    let text = fill("word ");
    let units = text.encode_utf16().count();
    let entities = (0..20_000)
        .map(|i| MessageEntity {
            url: None,
            ..MessageEntity::text_link(i, units, "")
        })
        .collect();
    let message = Message {
        text: Some(text.clone()),
        entities,
        ..Message::default()
    };
    timed("extract", &text, || {
        assert!(extract(&message, Options::default()).is_empty());
    });
}

/// The Python package's own cases (tests/test_links.py).
#[test]
fn long_whitespace_runs_stay_fast() {
    let space = |n: usize| " ".repeat(n);
    let texts = [
        format!("t{}dot{}x", space(1000), space(3000)),
        format!("t{}x", space(4000)),
        format!("telegram{}[{}", space(2000), space(2000)),
        format!("t . me{}x", space(4000)),
    ];
    for text in texts {
        let start = Instant::now();
        find_links(&text, Options::default());
        assert!(start.elapsed() < Duration::from_millis(500));
    }
}

/// Pieces that look like the start of a disguised link, a Markdown link or
/// an HTML link, repeated without ever finishing, or always finishing.
fn disguise_inputs() -> Vec<String> {
    let mut inputs: Vec<String> = [
        "a . ",
        "a .",
        "a. ",
        "a dot ",
        " dot",
        "a dot b dot ",
        "a [.] ",
        "a[.]",
        "a[.",
        "a(dot)",
        "a (dot",
        "a{.}b",
        "a<dot>",
        "a[точка]",
        "a точка ",
        "a,b",
        "a , b",
        "a·b·",
        "a.b , ",
        "a.b . c.d ",
        "x . x . x . x . x . x . ",
        "x dot com ",
        "x . com ",
        "x . com/",
        "x.com / a / b / c / d / ",
        "t . me / a / b / c / ",
        "t,me/",
        "wa . me / ",
        "www.",
        "www . ",
        "hxxp://",
        "hxxps[:]//",
        "hxxp://a[.]",
        "https : // ",
        "https : // a . ",
        "https[://]",
        "http :",
        "skype:",
        "skype:a",
        "whatsapp://",
        "weixin://dl/",
        "ａ．",
        "ｅ．ｃｏｍ",
        "a。",
        "a\u{200b}.",
        "a\u{200b}",
        "\u{200b}a.\u{200b}",
        "a.b\u{ad}",
        "访问a.com",
        "a.com访问",
        "点",
        "1.2.3.4",
        "1.2.3.4:",
        "1.2.3.4:80/a",
        "a.com@",
        "a.b.",
        "A.B",
        "a.com.{",
        "[",
        "](",
        "[a](",
        "[a](b",
        "[a](<",
        "[a](b \"",
        "[a](b)",
        "![a](",
        "\\[",
        "<a ",
        "<a href=",
        "<a href=\"",
        "<a href='a.com'",
        "<a >",
        "<a href=a.com>",
        "<a href=a.com>x</a>",
        "</a",
        "</a>",
        "&",
        "&#",
        "&amp;",
        "<",
        ">",
        "\"",
    ]
    .iter()
    .map(|piece| fill(piece))
    .collect();
    for (head, run, tail) in [
        ("a", " ", ".com"),
        ("a .", " ", "com"),
        ("a", " ", "dot com"),
        ("a dot", " ", "com"),
        ("a", ".a", " . com"),
        ("a", " . a", ".com"),
        ("https", " ", "://a.com"),
        ("https :", " ", "//a.com"),
        ("https://a", " . a", ""),
        ("a.com/", "(", ")"),
        ("a.com/", "`", ""),
        ("a.com/", "](", ""),
        ("t . me", " ", "/a"),
        ("t . me /", " ", "a"),
        ("a", "\u{200b}", ".com"),
        ("a.", "\u{200b}", "com"),
        ("a", "[", ".]com"),
        ("a[", " ", ".]com"),
        ("[a](", "(", ")"),
        ("[a](b", " ", ")"),
        ("[a](b \"", "t", "\")"),
        ("[", "[", "](a.com)"),
        ("<a ", "x ", "href=a.com>"),
        ("<a href=\"", "a", "\">"),
        ("<a href=a.com>", "x", "</a>"),
        ("<a href=a.com>", "<", "</a>"),
        ("<a href=a.com", " ", ">"),
        ("", "<a x=\"", ">"),
        ("", "&#x", ";"),
    ] {
        inputs.push(format!("{head}{}{tail}", fill(run)));
    }
    inputs
}

#[test]
fn findings_stay_fast() {
    let options = targa_links::FindOptions::new().mentions(true);
    for (n, input) in inputs().into_iter().chain(disguise_inputs()).enumerate() {
        timed("findings", &input, || {
            targa_links::findings_with(&input, &options);
        });
        if n % 3 == 0 {
            timed("app_link", &input, || {
                targa_links::app_link(&input);
            });
        }
    }
}

#[test]
fn marked_up_findings_stay_fast() {
    let options = targa_links::FindOptions::new();
    for (n, input) in inputs().into_iter().step_by(5).chain(disguise_inputs()).enumerate() {
        timed("findings_markdown", &input, || {
            targa_links::findings_markdown(&input, &options);
        });
        timed("findings_html", &input, || {
            targa_links::findings_html(&input, &options);
        });
        if n % 3 == 0 {
            timed("is_deceptive", &input, || {
                targa_links::is_deceptive(&input, &input);
            });
        }
    }
}
