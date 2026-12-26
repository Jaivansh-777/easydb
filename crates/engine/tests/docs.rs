//! Every EasyQuery example in the documentation must be a valid query.
use easydb_engine::query::parser::{Params, parse};
use easydb_engine::{Database, ErrorCode};

#[test]
fn every_documented_query_is_valid() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path()).unwrap();
    let verbs = [
        "show", "get", "find", "list", "count", "how", "add", "update", "delete",
    ];
    let mut seen = 0;
    for file in [
        "README.md",
        "docs/GETTING_STARTED.md",
        "docs/QUERY_LANGUAGE.md",
    ] {
        let text = std::fs::read_to_string(format!("{root}{file}")).unwrap();
        let mut inside = false;
        for line in text.lines() {
            if line.starts_with("```") {
                inside = line == "```text";
            } else if inside && verbs.contains(&line.split(' ').next().unwrap()) {
                seen += 1;
                if let Err(e) = db.query(line, &Params::new()) {
                    // The collection may not exist here. Anything else is a mistake in the docs.
                    assert_eq!(e.code, ErrorCode::CollectionNotFound, "{file}: {line}\n{e}");
                }
            }
        }
    }
    assert!(seen >= 30, "only {seen} examples found");
}

/// Every phrase in the table of comparisons, either complete or followed by a value.
#[test]
fn every_documented_comparison_is_valid() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/QUERY_LANGUAGE.md"
    ))
    .unwrap();
    let table = text
        .split("| Meaning | Write |")
        .nth(1)
        .unwrap()
        .split("\n\n")
        .next()
        .unwrap();
    let mut seen = 0;
    for phrase in table.split('`').skip(1).step_by(2) {
        let query = match phrase.strip_prefix("not ") {
            Some(_) => format!("find customers where {phrase}"),
            None => format!("find customers where age {phrase}"),
        };
        let valid = |q: &str| parse(q, &Params::new()).is_ok();
        assert!(valid(&query) || valid(&format!("{query} 5")), "{query}");
        seen += 1;
    }
    assert!(seen >= 30, "only {seen} phrases found");
}
