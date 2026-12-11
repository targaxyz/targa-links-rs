//! Any text, any options: the plain-text, Markdown and HTML entry points
//! may not panic, and every finding must keep its shape: a link with a
//! scheme, a label made of a known app and form, and a span that lies
//! inside the text on character boundaries.
//!
//!     cargo +nightly fuzz run findings

#![no_main]

use libfuzzer_sys::fuzz_target;
use targa_links::{
    app_link, app_links_with, apps, findings, findings_html, findings_markdown, findings_with, is_deceptive,
    Confidence, FindOptions, Finding, FindingKind, FORMS,
};

fn check(text: &str, found: &[Finding], lowest: Confidence) {
    let apps = apps();
    let mut last = 0;
    for finding in found {
        assert_eq!(finding.kind, FindingKind::Link);
        assert!(finding.value.contains(':'), "{finding:?}");
        assert!(finding.confidence >= lowest);
        assert!(!finding.reasons.is_empty());
        let span = finding.span.expect("a finding in text has a span");
        let covered = span.slice(text).expect("the span fits the text");
        assert!(!covered.is_empty());
        assert!(span.start >= last, "findings come in order");
        last = span.start;
        let known = finding.label == "web"
            || finding.label.split_once('_').is_some_and(|(app, form)| {
                apps.contains(&app) && FORMS.iter().any(|known| known.as_str() == form)
            });
        assert!(known, "{finding:?}");
    }
}

// The first byte picks the options, the rest is the text. Plain bytes, so
// the corpus can be seeded with real lines (scripts/fuzz_seed.py).
fuzz_target!(|data: &[u8]| {
    let (&flags, rest) = data.split_first().unwrap_or((&0, &[]));
    let text = String::from_utf8_lossy(rest);
    let text = text.as_ref();
    let lowest = [Confidence::Low, Confidence::Low, Confidence::Medium, Confidence::High][(flags >> 6) as usize];
    let mut options = FindOptions::new()
        .plain(flags & 1 == 0)
        .schemeless(flags & 2 == 0)
        .disguised(flags & 4 == 0)
        .mentions(flags & 8 != 0)
        .min_confidence(lowest);
    let allow: &[&str] = match (flags >> 4) & 3 {
        0 => &[],
        1 => &["example.com", "T.ME"],
        2 => &["", ".", "*.", "com", "*.wa.me"],
        _ => &[text],
    };
    for host in allow {
        options = options.allow(*host);
    }

    let found = findings_with(text, &options);
    check(text, &found, lowest);
    // The richer result says the same.
    let links = app_links_with(text, &options);
    assert_eq!(links.len(), found.len());
    for (link, finding) in links.iter().zip(&found) {
        assert_eq!(link.to_finding(), *finding);
        // Read on its own, the URL leads to the same place.
        let alone = app_link(&link.url);
        assert_eq!((alone.label(), &alone.host), (link.label(), &link.host));
    }

    check(text, &findings(text), Confidence::Low);
    check(text, &findings_markdown(text, &options), lowest);
    check(text, &findings_html(text, &options), lowest);
    app_link(text);
    is_deceptive(text, text);
});
