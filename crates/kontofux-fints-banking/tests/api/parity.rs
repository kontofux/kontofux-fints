//! The two facades are twins (docs/API.md §7): every public
//! method of `blocking::Bank` and `blocking::BankBuilder` exists in
//! `client::Bank` and `client::BankBuilder` with the same name and the same
//! parameters, and the other way round. Both run the same plans; this text
//! check keeps their surfaces from drifting apart.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The public functions of the source files in `dir`, as
/// `name(parameters) -> result` without `async` and white space.
fn signatures(dir: &str) -> BTreeSet<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(dir);
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(&root).unwrap() {
        let source = fs::read_to_string(entry.unwrap().path()).unwrap();
        let mut rest = source.as_str();
        while let Some(start) = rest.find("pub ") {
            rest = &rest[start + 4..];
            let item = rest.trim_start_matches("async ");
            let Some(item) = item.strip_prefix("fn ") else { continue };
            let end = item.find(['{', ';']).unwrap_or(item.len());
            let signature: String = item[..end].chars().filter(|c| !c.is_whitespace()).collect();
            found.insert(signature);
        }
    }
    found
}

#[test]
fn both_facades_have_the_same_methods_with_the_same_parameters() {
    let (blocking, client) = (signatures("blocking"), signatures("client"));

    assert!(blocking.len() > 50, "the methods were not found: {blocking:?}");
    let only_blocking: Vec<_> = blocking.difference(&client).collect();
    let only_client: Vec<_> = client.difference(&blocking).collect();
    assert!(
        only_blocking.is_empty() && only_client.is_empty(),
        "blocking only: {only_blocking:#?}\nclient only: {only_client:#?}"
    );
}
