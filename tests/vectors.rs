//! Replays answers recorded from the Python package (tests/vectors.json, a
//! copy of the JavaScript port's test/vectors.json), so the ports stay in step.

use serde_json::{json, Value};
use targa_links::{
    add_to_group_link, classify, extract, find_links, GroupLinkOptions, InlineKeyboardButton, InlineKeyboardMarkup,
    Link, LoginUrl, Message, MessageEntity, Options, User, WebAppInfo,
};

fn vectors() -> Value {
    serde_json::from_str(include_str!("vectors.json")).unwrap()
}

/// A link as the Python package's `dataclasses.asdict` gives it.
fn plain(link: &Link) -> Value {
    json!({
        "url": link.url,
        "kind": link.kind.as_str(),
        "source": link.source.as_str(),
        "host": link.host,
        "username": link.username,
        "param": link.param,
        "label": link.label,
        "deceptive": link.deceptive,
    })
}

fn plain_all(links: &[Link]) -> Value {
    links.iter().map(plain).collect()
}

fn string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn entities(value: &Value) -> Vec<MessageEntity> {
    let list = value.as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter()
        .map(|e| MessageEntity {
            kind: string(&e["type"]).unwrap_or_default(),
            offset: e["offset"].as_u64().unwrap_or(0) as usize,
            length: e["length"].as_u64().unwrap_or(0) as usize,
            url: string(&e["url"]),
            user: e["user"]["id"].as_i64().map(|id| User { id }),
        })
        .collect()
}

/// A message built field by field, as code without the `serde` feature does.
fn message(value: &Value) -> Message {
    let rows = value["reply_markup"]["inline_keyboard"].as_array();
    let button = |b: &Value| InlineKeyboardButton {
        text: string(&b["text"]),
        url: string(&b["url"]),
        web_app: string(&b["web_app"]["url"]).map(|url| WebAppInfo { url }),
        login_url: string(&b["login_url"]["url"]).map(|url| LoginUrl { url }),
    };
    Message {
        text: string(&value["text"]),
        entities: entities(&value["entities"]),
        caption: string(&value["caption"]),
        caption_entities: entities(&value["caption_entities"]),
        reply_markup: rows.map(|rows| InlineKeyboardMarkup {
            inline_keyboard: rows
                .iter()
                .map(|row| row.as_array().unwrap().iter().map(button).collect())
                .collect(),
        }),
    }
}

#[test]
fn recorded_for_this_version() {
    // The vectors were recorded from the Python package 0.1.2. The crate has
    // since added API of its own (0.2.0); what the vectors cover is unchanged.
    assert_eq!(vectors()["python_package"], "0.1.2");
}

#[test]
fn classify_vectors() {
    let v = vectors();
    let cases = v["classify"].as_array().unwrap();
    assert_eq!(cases.len(), 73);
    for case in cases {
        let url = case[0].as_str().unwrap();
        assert_eq!(classify(url).as_str(), case[1].as_str().unwrap(), "{url:?}");
    }
}

#[test]
fn find_links_vectors() {
    let v = vectors();
    let cases = v["find"].as_array().unwrap();
    assert_eq!(cases.len(), 40);
    for case in cases {
        let text = case[0].as_str().unwrap();
        assert_eq!(plain_all(&find_links(text, Options::default())), case[1], "{text:?}");
        assert_eq!(
            plain_all(&find_links(text, Options { mentions: false })),
            case[2],
            "{text:?}"
        );
    }
}

#[test]
fn extract_vectors() {
    let v = vectors();
    let cases = v["messages"].as_array().unwrap();
    assert_eq!(cases.len(), 240);
    for case in cases {
        let links = extract(&message(&case[0]), Options::default());
        assert_eq!(plain_all(&links), case[1], "{}", case[0]);
    }
}

/// The same messages read from JSON, and the links written back to JSON.
#[cfg(feature = "serde")]
#[test]
fn extract_vectors_through_serde() {
    let v = vectors();
    for case in v["messages"].as_array().unwrap() {
        let from_json: Message = serde_json::from_value(case[0].clone()).unwrap();
        assert_eq!(from_json, message(&case[0]), "{}", case[0]);
        let links = extract(&from_json, Options::default());
        assert_eq!(serde_json::to_value(&links).unwrap(), case[1], "{}", case[0]);
        let back: Vec<Link> = serde_json::from_value(case[1].clone()).unwrap();
        assert_eq!(back, links);
    }
}

#[test]
fn add_to_group_link_vectors() {
    let v = vectors();
    let cases = v["builder"].as_array().unwrap();
    assert_eq!(cases.len(), 300);
    for case in cases {
        let rights: Vec<&str> = case[1]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_str().unwrap())
            .collect();
        let options = GroupLinkOptions {
            rights: &rights,
            source: case[2].as_str(),
            channel: case[3].as_bool().unwrap(),
        };
        let got = add_to_group_link(case[0].as_str().unwrap(), &options).ok();
        assert_eq!(got.as_deref(), case[4].as_str(), "{case}");
    }
}
