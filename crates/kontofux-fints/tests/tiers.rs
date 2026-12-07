//! The stability tiers of docs/API.md §2, checked on the source: code that
//! stands for an application keeps to the stable tier, so a change of the
//! unstable one can never break it unnoticed (§2.4).
//!
//! Stable-only code is this crate's consumer API tests (`tests/api`), its
//! examples, and the library, examples and API tests of the stable
//! companion crates.
//! Each must name no module and no item of tier 2: the protocol modules
//! (`v3`, `dialog`, `security`, `text`), the key medium (`rah`), the table
//! macros, `op::Custom` and the few protocol items of stable modules.
//! Comments are left out: documentation may mention them.
//!
//! The companions are siblings in this repository; outside of it (a
//! packaged crate) only this crate's own directories are checked.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};

/// Modules of tier 2, as `kontofux_fints::<module>`.
const UNSTABLE_MODULES: &[&str] = &["v3", "dialog", "security", "rah", "text", "segment", "group"];

/// Items of tier 2 in stable modules, as `<module>::<item>`.
const UNSTABLE_ITEMS: &[(&str, &[&str])] = &[
    ("op", &["Custom", "RawReply"]),
    ("feedback", &["Verdict"]),
    ("compat", &["Profile", "Deviations"]),
    ("env", &["Env"]),
];

/// Methods of tier 2 on stable types.
/// (`Credentials::medium` is left out: other types have a `medium()` too.)
const UNSTABLE_METHODS: &[&str] = &[".catalog()", "Credentials::key(", ".order_verdict(", ".verdict("];

/// The stable crates beside this one whose library and examples are
/// checked (docs/API.md §2.3).
const STABLE_COMPANIONS: &[&str] = &[
    "kontofux-fints-banking",
    "kontofux-fints-http",
    "kontofux-fints-store-fs",
    "kontofux-fints-banks",
    "kontofux-fints-types",
    "kontofux-fints-formats",
];

fn source_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            source_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// The code of a file without comments, on one line: a `use` group that
/// spans lines reads as one.
fn code(text: &str) -> String {
    let lines = text.lines().map(|line| line.find("//").map_or(line, |at| &line[..at]));
    lines.collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_identifier(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The names `base` (a path ending in `::`) reaches in `code`: the one
/// after it, or every name of a group `base{…}`.
fn names_after<'a>(code: &'a str, base: &str) -> Vec<&'a str> {
    let mut names = Vec::new();
    for (at, _) in code.match_indices(base) {
        if code[..at].ends_with(is_identifier) {
            continue;
        }
        let rest = &code[at + base.len()..];
        if let Some(group) = rest.strip_prefix('{') {
            let end = group.find('}').unwrap_or(group.len());
            names.extend(group[..end].split(|c: char| !is_identifier(c)).filter(|name| !name.is_empty()));
        } else {
            let end = rest.find(|c: char| !is_identifier(c)).unwrap_or(rest.len());
            names.push(&rest[..end]);
        }
    }
    names
}

/// Every tier-2 path or method `code` uses.
fn unstable_uses(code: &str) -> Vec<String> {
    let mut found: Vec<String> = names_after(code, "kontofux_fints::")
        .into_iter()
        .filter(|name| UNSTABLE_MODULES.contains(name))
        .map(|name| format!("kontofux_fints::{name}"))
        .collect();
    for (module, items) in UNSTABLE_ITEMS {
        let names = names_after(code, &format!("{module}::"));
        found.extend(names.into_iter().filter(|name| items.contains(name)).map(|name| format!("{module}::{name}")));
    }
    found.extend(UNSTABLE_METHODS.iter().filter(|method| code.contains(*method)).map(|method| (*method).to_owned()));
    found
}

/// The directories of stable-only code, relative to this crate.
fn stable_only_directories() -> Vec<PathBuf> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut directories = vec![here.join("tests/api"), here.join("examples")];
    let siblings = here.parent().unwrap();
    for companion in STABLE_COMPANIONS {
        let crate_dir = siblings.join(companion);
        if crate_dir.join("Cargo.toml").is_file() {
            directories.extend([crate_dir.join("src"), crate_dir.join("examples"), crate_dir.join("tests/api")]);
        }
    }
    directories
}

#[test]
fn stable_only_code_uses_no_unstable_item() {
    let mut files = Vec::new();
    for directory in stable_only_directories() {
        source_files(&directory, &mut files);
    }
    assert!(files.len() > 50, "the sources were not found");
    let violations: Vec<String> = files
        .iter()
        .flat_map(|file| {
            let uses = unstable_uses(&code(&fs::read_to_string(file).unwrap()));
            uses.into_iter().map(move |used| format!("{} uses {used}", file.display()))
        })
        .collect();
    assert!(violations.is_empty(), "tier-2 items in stable-only code (docs/API.md §2.4):\n{}", violations.join("\n"));
}

#[test]
fn the_scanner_finds_every_kind_of_use() {
    assert_eq!(unstable_uses(&code("use kontofux_fints::v3::segment::EncodeError;")), ["kontofux_fints::v3"]);
    assert_eq!(unstable_uses(&code("use kontofux_fints::{\n    Error,\n    dialog,\n};")), ["kontofux_fints::dialog"]);
    assert_eq!(unstable_uses(&code("use kontofux_fints::op::{Balance, Custom};")), ["op::Custom"]);
    assert_eq!(unstable_uses(&code("let c = state.bank().unwrap().catalog();")), [".catalog()"]);
    assert_eq!(unstable_uses(&code("kontofux_fints::segment! { }")), ["kontofux_fints::segment"]);
}

#[test]
fn the_scanner_leaves_stable_code_and_comments_alone() {
    let stable = "use kontofux_fints::op::{Balance, OperationKind};\nlet kind = OperationKind::Custom;\n\
                  // kontofux_fints::v3 is mentioned only\nuse kontofux_fints::error::EncodeError;\n\
                  use kontofux_fints_formats::text::Text;";
    assert!(unstable_uses(&code(stable)).is_empty(), "{:?}", unstable_uses(&code(stable)));
}
