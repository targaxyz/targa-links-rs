# Changelog

All notable changes to this crate are written here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate
follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html). The
version number matches the Python package
[targa-links](https://github.com/targaxyz/targa-links) whose behaviour it
reproduces.

## [Unreleased]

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
