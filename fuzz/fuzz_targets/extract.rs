//! Any message, any text, any URL: nothing may panic, and the answers must
//! keep their shape.
//!
//!     cargo +nightly fuzz run extract

#![no_main]

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use targa_links::{
    add_to_group_link, classify, extract, find_links, GroupLinkOptions, InlineKeyboardButton, LoginUrl, Message,
    MessageEntity, Options, Source, User, WebAppInfo,
};

#[derive(Arbitrary, Debug)]
struct Entity {
    kind: u8,
    offset: u16,
    length: u16,
    huge: bool,
    url: Option<String>,
    user: Option<i64>,
}

#[derive(Arbitrary, Debug)]
struct Button {
    text: Option<String>,
    url: Option<String>,
    web_app: Option<String>,
    login_url: Option<String>,
}

#[derive(Arbitrary, Debug)]
struct Input {
    text: Option<String>,
    entities: Vec<Entity>,
    caption: Option<String>,
    caption_entities: Vec<Entity>,
    buttons: Option<Vec<Vec<Button>>>,
    mentions: bool,
    rights: Vec<String>,
    source: Option<String>,
    channel: bool,
}

const KINDS: [&str; 7] = ["url", "text_link", "mention", "text_mention", "bold", "Type.TEXT_LINK", ""];

fn entities(list: &[Entity]) -> Vec<MessageEntity> {
    list.iter()
        .map(|e| MessageEntity {
            kind: KINDS[e.kind as usize % KINDS.len()].to_owned(),
            offset: if e.huge { usize::MAX - e.offset as usize } else { e.offset as usize },
            length: if e.huge { usize::MAX } else { e.length as usize },
            url: e.url.clone(),
            user: e.user.map(|id| User { id }),
        })
        .collect()
}

fuzz_target!(|input: Input| {
    let options = Options { mentions: input.mentions };
    let message = Message {
        text: input.text.clone(),
        entities: entities(&input.entities),
        caption: input.caption.clone(),
        caption_entities: entities(&input.caption_entities),
        reply_markup: input.buttons.as_ref().map(|rows| {
            let button = |b: &Button| InlineKeyboardButton {
                text: b.text.clone(),
                url: b.url.clone(),
                web_app: b.web_app.clone().map(|url| WebAppInfo { url }),
                login_url: b.login_url.clone().map(|url| LoginUrl { url }),
            };
            let rows: Vec<Vec<_>> = rows.iter().map(|row| row.iter().map(button).collect()).collect();
            rows.into()
        }),
    };

    let links = extract(&message, options);
    // Grouped by source, and no mentions when they were not asked for.
    assert!(links.windows(2).all(|pair| pair[0].source <= pair[1].source));
    assert!(input.mentions || links.iter().all(|link| link.source != Source::Mention));
    for link in &links {
        assert!(link.label.is_some() || !link.deceptive);
        classify(&link.url);
    }

    for text in [&input.text, &input.caption].into_iter().flatten() {
        let found = find_links(text, options);
        assert!(found
            .iter()
            .all(|link| matches!(link.source, Source::Text | Source::Spaced | Source::Mention)));
        // Every link found in plain text has a scheme and reads back the same.
        for link in &found {
            assert!(link.url.contains(':'));
            assert_eq!(classify(&link.url), link.kind);
        }
        classify(text);

        let rights: Vec<&str> = input.rights.iter().map(String::as_str).collect();
        let group = GroupLinkOptions {
            rights: &rights,
            source: input.source.as_deref(),
            channel: input.channel,
        };
        if let Ok(url) = add_to_group_link(text, &group) {
            assert_eq!(classify(&url), targa_links::Kind::Bot);
        }
    }
});
