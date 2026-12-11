# Changelog

All notable changes to this crate are written here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html). The
Telegram functions (`extract`, `find_links`, `classify`,
`add_to_group_link`) reproduce the Python package
[targa-links](https://github.com/targaxyz/targa-links-py) 0.1.2.

## [Unreleased]

## [0.2.2] - 2026-12-11

### Changed

- Examples, docs and tests use only fictional contacts: example domains,
  sample mailboxes, demo handles and fictional phone ranges. No change to the
  library.

## [0.2.1] - 2026-12-11

### Changed

- Test corpora now use fictional or unassigned phone ranges, example domains,
  sample mailboxes and demo handles, so no test entry can point at a real
  person or account. Their shared home is
  [targa-testdata](https://github.com/targaxyz/targa-testdata). No change to
  the library.

## [0.2.0] - 2026-12-11

Links on any platform. Everything here is added; `extract`, `find_links`,
`classify` and `add_to_group_link` give the same results as in 0.1.2.

### Added

- `findings` and `findings_with`: every link in plain text as a
  `targa_finding::Finding` with label, normal URL, byte span in the
  original text, confidence and reasons.
- `app_links`, `app_links_with` and `app_link`: the same links as `AppLink`,
  with app, `Form` (`invite`, `profile`, `message`, `bot`, `web`), URL, host
  and handle or code. `apps()` lists the apps.
- Labels for 19 apps: WhatsApp, Telegram, Discord, Signal, LINE, Messenger,
  Instagram, WeChat, Snapchat, Viber, Skype, Zoom, Google Meet, Microsoft
  Teams, Slack, KakaoTalk, Threema, QQ and VK. The rules are data in
  `data/apps.json`; adding an app needs no code.
- Disguised links on any host: `hxxp`, `[.]`, `(.)`, `{.}`, `[dot]`,
  ` (dot) `, "dot" as a word, spaces around dots, slashes and the scheme,
  fullwidth characters, invisible characters, and links without a scheme.
- Confidence (`high`, `medium`, `low`) and stable reason codes: `plain`,
  `no_scheme`, `defanged`, `spaced`, `dot_as_word`, `dot_lookalike`,
  `fullwidth`, `invisible_characters`, `shortener`, `punycode_host`,
  `ip_host`, `credentials_in_url`, `uncommon_tld`, `missing_space`,
  `code_name`, `product_name`, `behind_text`, `label_mismatch`, `mention`.
- `FindOptions`: an allow list for a platform's own hosts (with their
  subdomains), a switch per family of links, and a minimum confidence.
- `is_deceptive(label_text, url)` for any platform, and the readers
  `findings_markdown` and `findings_html` for links behind words.
- A shortener list and the lists that tell links from ordinary text, in
  `data/hosts.json`.
- Two test corpora, `tests/innocent.json` (342 lines, none may give a
  medium or high finding) and `tests/disguised.json` (334 links with the
  URL and label expected; 320 found, 308 at medium or high).
- A second fuzz target, `findings`, and `scripts/fuzz_seed.py`.
- `examples/findings.rs`: print the findings for a text.

### Changed

- New dependency: `targa-finding`, the result type shared by the Targa
  tools, re-exported as `targa_links::targa_finding`. The `serde` feature
  turns on its `serde` feature too.
- The version number no longer follows the Python package.

## [0.1.2] - 2026-12-11

### Added

- First release of the Rust port, giving the same answers as the Python
  package 0.1.2 and the JavaScript port.
- `extract`: every link in a Telegram message (text or caption, entities,
  spaced-out links, inline buttons), each with its kind and source.
- `find_links`: links in plain text (shown links, spaced-out Telegram links,
  @mentions).
- `classify`: what a URL points to, one of 11 kinds.
- `add_to_group_link`: the link that adds a bot to a group or channel with
  the admin rights it needs and a source tag.
- `Message` and its parts as plain structs, with entity offsets in UTF-16
  code units as the Bot API counts them.
- Optional `serde` feature: read a Bot API message from JSON, write links
  as JSON.
- Hand-written scanners instead of regular expressions: no backtracking,
  no panics, no `unsafe` code. A fuzz target under `fuzz/`.
