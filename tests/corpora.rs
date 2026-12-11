//! Two corpora, kept as JSON so the Python and JavaScript packages can
//! replay the same lines.
//!
//! - `innocent.json`: ordinary lines that hold no link. None may give a
//!   finding of medium or high confidence.
//! - `disguised.json`: links written so an app does not make them
//!   clickable, each with the URL and label expected. The test measures how
//!   many are found and fails when the rate drops below what was measured
//!   when the corpus was last extended.
//!
//! Run with `--nocapture` to see the rates and every miss.

use targa_links::{findings, Confidence};

fn load(file: &str) -> serde_json::Value {
    let path = format!("{}/tests/{file}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn innocent_lines_give_no_medium_or_high_finding() {
    let corpus = load("innocent.json");
    let lines = corpus["lines"].as_array().unwrap();
    assert!(lines.len() >= 300);
    let mut alarms = Vec::new();
    let mut hints = 0;
    for line in lines {
        let line = line.as_str().unwrap();
        for finding in findings(line) {
            assert_eq!(finding.span.unwrap().slice(line).map(str::is_empty), Some(false));
            if finding.confidence >= Confidence::Medium {
                alarms.push(format!("{line:?} -> {} ({})", finding.value, finding.confidence));
            } else {
                hints += 1;
            }
        }
    }
    println!(
        "innocent: {} lines, {} false alarms at medium or high, {hints} low-confidence hints",
        lines.len(),
        alarms.len()
    );
    assert!(alarms.is_empty(), "false alarms:\n{}", alarms.join("\n"));
}

#[test]
fn disguised_links_are_found() {
    let corpus = load("disguised.json");
    let cases = corpus["cases"].as_array().unwrap();
    assert!(cases.len() >= 300);
    let (mut found, mut sure) = (0, 0);
    let mut missed = Vec::new();
    for case in cases {
        let text = case["text"].as_str().unwrap();
        let (value, label) = (case["value"].as_str().unwrap(), case["label"].as_str().unwrap());
        let all = findings(text);
        for finding in &all {
            let span = finding.span.unwrap();
            assert_eq!(span.slice(text).map(str::is_empty), Some(false), "{text:?}");
        }
        match all.iter().find(|f| f.value == value && f.label == label) {
            Some(hit) => {
                found += 1;
                sure += usize::from(hit.confidence >= Confidence::Medium);
            }
            None => {
                let got: Vec<String> = all.iter().map(|f| format!("{} {}", f.label, f.value)).collect();
                missed.push(format!("{text:?}: wanted {label} {value}, got {got:?}"));
            }
        }
    }
    let percent = |n: usize| 100.0 * n as f64 / cases.len() as f64;
    println!(
        "disguised: {} lines, {found} found ({:.1}%), {sure} at medium or high ({:.1}%)",
        cases.len(),
        percent(found),
        percent(sure)
    );
    for miss in &missed {
        println!("  missed {miss}");
    }
    // The floors are what was measured; a change that lowers them is a regression.
    assert!(found >= FOUND_FLOOR, "found {found}, floor {FOUND_FLOOR}");
    assert!(sure >= SURE_FLOOR, "medium or high {sure}, floor {SURE_FLOOR}");
}

const FOUND_FLOOR: usize = 320;
const SURE_FLOOR: usize = 308;
