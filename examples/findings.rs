//! Prints the links found in each line of standard input, or in the
//! arguments:
//!
//!     cargo run --example findings -- "join t . me/+AbC or hxxp://example[.]com"
//!     cargo run --example findings < messages.txt

use std::io::BufRead;

use targa_links::findings;

fn show(text: &str) {
    println!("{text}");
    for finding in findings(text) {
        let codes: Vec<&str> = finding.reasons.iter().map(|reason| reason.code.as_str()).collect();
        let span = finding
            .span
            .map_or(String::new(), |span| format!("{}..{}", span.start, span.end));
        println!(
            "  {:<6} {:<18} {}  [{}] at {span}",
            finding.confidence,
            finding.label,
            finding.value,
            codes.join(", "),
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            show(&line);
        }
    } else {
        for text in &args {
            show(text);
        }
    }
}
