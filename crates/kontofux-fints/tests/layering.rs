//! The layer rule of docs/ARCHITECTURE.md §3, checked on the source: a module
//! may refer to modules of its own layer, of lower layers and to the neutral
//! modules, never to a layer above. Neutral modules refer only to each other.
//!
//! References in comments and documentation do not count: a lower layer may
//! *mention* a higher one.
//!
//! The check reads `crate::` paths and `super::` paths, resolved level by
//! level (inline modules counted). It does not see a module reached through
//! a re-export of an allowed module (`crate::op::Operation` is
//! `crate::dialog::Operation`): such a path names the higher module and is
//! reported as what it says.
//!
//! A second check keeps the engine sans-IO (docs/ARCHITECTURE.md §7): no
//! module but `env` names a file, socket, thread, process, environment
//! variable, clock, random number generator or logger.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};

/// Every module of the crate with its layer. 0 is neutral; (a) to (f) are 1 to 6.
const LAYERS: &[(&str, u8)] = &[
    ("sealed", 0),
    ("types", 0),
    ("text", 0),
    ("base64", 0),
    ("limits", 0),
    ("payload", 0),
    ("env", 0),
    ("trace", 0),
    ("compat", 0),
    ("feedback", 0),
    ("transport", 0),
    ("cancel", 0),
    ("setup", 0),
    ("store", 0),
    ("v3::wire", 1),
    ("v3::segment", 2),
    ("v3::message", 2),
    ("security", 3),
    ("rah", 3),
    ("persist", 4),
    ("error", 4),
    ("state", 4),
    ("sca", 4),
    ("dialog", 4),
    ("outcome", 4),
    ("op", 5),
    ("journal", 6),
    ("driver", 6),
    ("client", 6),
    ("blocking", 6),
];

/// Modules that only declare their submodules: no layer of their own.
const DECLARING_ONLY: &[&str] = &["v3"];

/// Items re-exported at the crate root, with the module they come from.
const ROOT_ITEMS: &[(&str, &str)] = &[
    ("Error", "error"),
    ("segment", "v3::segment"),
    ("group", "v3::segment"),
    ("__segment_status", "v3::segment"),
    ("__segment_repeat", "v3::segment"),
    ("__segment_markers", "v3::segment"),
    ("__segment_marker_known", "v3::segment"),
    ("__segment_adjust", "v3::segment"),
    ("__segment_debug_field", "v3::segment"),
    ("__segment_rules", "v3::segment"),
    ("__group_may_be_empty", "v3::segment"),
    ("__segment_row", "v3::segment"),
    ("__segment_tolerated", "v3::segment"),
    ("__segment_canary", "v3::segment"),
    ("__table_common", "v3::segment"),
];

/// The layer of `module`: its own entry, or that of the nearest listed
/// ancestor, so that a module split into submodules (`v3::segment::admin`)
/// stays in the layer of its parent.
fn layer(module: &str) -> Option<u8> {
    let mut current = module;
    loop {
        if let Some((_, layer)) = LAYERS.iter().find(|(name, _)| *name == current) {
            return Some(*layer);
        }
        current = current.rsplit_once("::")?.0;
    }
}

fn source_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            source_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// The module a source file defines: `a/b.rs` and `a/b/mod.rs` define
/// `a::b`; `None` for the crate root.
fn module_of(src: &Path, file: &Path) -> Option<String> {
    let relative = file.strip_prefix(src).unwrap().with_extension("");
    let mut parts: Vec<_> = relative.iter().map(|part| part.to_str().unwrap()).collect();
    if parts.last() == Some(&"mod") {
        parts.pop();
    }
    match parts.as_slice() {
        ["lib"] => None,
        parts => Some(parts.join("::")),
    }
}

/// Whether `line` opens an inline module (`mod tests {`): the code after it
/// is one module deeper than the file's.
fn opens_inline_module(line: &str) -> bool {
    let line = line.trim_start();
    let line = line.strip_prefix("pub(crate) ").or_else(|| line.strip_prefix("pub ")).unwrap_or(line);
    line.strip_prefix("mod ").is_some_and(|rest| rest.trim_end().ends_with('{'))
}

fn identifier(text: &str) -> &str {
    let end = text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(text.len());
    &text[..end]
}

/// The modules a line of code in `module` refers to, through `crate::` paths
/// and through `super::` paths; `inline` is the depth of inline modules the
/// line is in (0 at file level).
fn references(module: &str, inline: usize, line: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(position) = rest.find("crate::") {
        rest = &rest[position + "crate::".len()..];
        found.push(crate_path(rest, line));
    }
    let mut rest = line;
    while let Some(position) = rest.find("super::") {
        let (chain, after) = super_chain(&rest[position..]);
        rest = after;
        found.extend(super_target(module, inline, chain, identifier(after)));
    }
    found
}

/// The module a `crate::` path names: its first segment, two for `v3`.
fn crate_path(rest: &str, line: &str) -> String {
    let first = identifier(rest);
    assert!(!first.is_empty(), "write one `use crate::module::…` per module, not a group: {line}");
    if first == "v3" {
        let second = identifier(rest[first.len()..].trim_start_matches("::"));
        format!("v3::{second}")
    } else if let Some((_, module)) = ROOT_ITEMS.iter().find(|(item, _)| *item == first) {
        (*module).to_owned()
    } else {
        first.to_owned()
    }
}

/// The number of `super::` at the start of `text` and what follows them.
fn super_chain(mut text: &str) -> (usize, &str) {
    let mut count = 0;
    while let Some(rest) = text.strip_prefix("super::") {
        count += 1;
        text = rest;
    }
    (count, text)
}

/// The module `chain` times `super::` and then `name` reach from `module`
/// at inline depth `inline`, resolved level by level: `None`
/// for an item of the file itself or a name that is no module.
fn super_target(module: &str, inline: usize, chain: usize, name: &str) -> Option<String> {
    let above_file = chain.checked_sub(inline).filter(|levels| *levels > 0)?;
    let parts: Vec<&str> = module.split("::").collect();
    let parent = &parts[..parts.len().checked_sub(above_file)?];
    if parent.is_empty() {
        if let Some((_, root)) = ROOT_ITEMS.iter().find(|(item, _)| *item == name) {
            return Some((*root).to_owned());
        }
        return layer(name).map(|_| name.to_owned());
    }
    let target = format!("{}::{name}", parent.join("::"));
    layer(&target).map(|_| target)
}

/// Paths and macros that do I/O, read a clock or randomness, or log: none
/// of them belongs into the sans-IO engine (docs/ARCHITECTURE.md §7).
/// Only `env` reaches the operating system, for the clock and the entropy
/// source the drivers default to.
const OUTSIDE_WORLD: &[&str] = &[
    "std::fs",
    "std::net",
    "std::thread",
    "std::process",
    "std::env::",
    "std::io::stdin",
    "std::io::stdout",
    "std::io::stderr",
    "SystemTime",
    "Instant::now",
    "std::time::Instant",
    "getrandom",
    "rand::",
    "println!",
    "eprintln!",
    "print!",
    "eprint!",
    "dbg!",
    "log::",
    "tracing::",
];

/// The modules allowed to reach the outside world.
const AT_THE_EDGE: &[&str] = &["env"];

/// The forbidden paths a line of code uses, each as a whole name (`log::`
/// is not found in `dialog::`).
fn outside_world(line: &str) -> Vec<&'static str> {
    let whole = |forbidden: &str| {
        line.match_indices(forbidden)
            .any(|(position, _)| !line[..position].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
    };
    OUTSIDE_WORLD.iter().copied().filter(|forbidden| whole(forbidden)).collect()
}

/// The code lines of a file outside its tests, with their numbers and the
/// depth of inline modules they are in. Comments are left out; the scan
/// stops at an inline test module (`#[cfg(test)]` before `mod`), which the
/// crate puts at the end of a file.
fn code_lines(text: &str) -> Vec<(usize, usize, &str)> {
    let mut lines = Vec::new();
    let (mut inline, mut test_next) = (0, false);
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        if opens_inline_module(line) {
            if test_next {
                break;
            }
            inline += 1;
        }
        test_next = trimmed.starts_with("#[cfg(test)]");
        lines.push((index + 1, inline, line));
    }
    lines
}

/// Every library source file outside the test modules, with its module.
fn library_files() -> Vec<(String, String)> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    source_files(&src, &mut files);
    assert!(files.len() > 20, "the sources were not found");
    files
        .iter()
        .filter_map(|file| Some((module_of(&src, file)?, fs::read_to_string(file).unwrap())))
        .filter(|(module, _)| !module.ends_with("::tests") && module != "tests")
        .collect()
}

#[test]
fn no_module_refers_to_a_layer_above_it() {
    let mut violations = Vec::new();
    for (module, text) in library_files() {
        if DECLARING_ONLY.contains(&module.as_str()) {
            assert!(
                code_lines(&text).iter().all(|(_, _, line)| line.trim().is_empty() || line.starts_with("pub mod "))
            );
            continue;
        }
        let own = layer(&module).unwrap_or_else(|| panic!("module `{module}` has no layer: add it to LAYERS"));
        for (number, inline, line) in code_lines(&text) {
            for target in references(&module, inline, line) {
                let other = layer(&target).unwrap_or_else(|| panic!("`crate::{target}` in {module} has no layer"));
                let allowed = if own == 0 { other == 0 } else { other <= own };
                if !allowed {
                    violations.push(format!("{module} (layer {own}) uses {target} (layer {other}) in line {number}"));
                }
            }
        }
    }
    assert!(violations.is_empty(), "layer violations:\n{}", violations.join("\n"));
}

#[test]
fn the_engine_does_no_io_and_reads_no_clock_or_randomness() {
    let mut violations = Vec::new();
    for (module, text) in library_files() {
        if AT_THE_EDGE.contains(&module.as_str()) {
            continue;
        }
        for (number, _, line) in code_lines(&text) {
            violations.extend(outside_world(line).iter().map(|used| format!("{module} uses {used} in line {number}")));
        }
    }
    assert!(violations.is_empty(), "the outside world reached from the engine:\n{}", violations.join("\n"));
}

#[test]
fn the_outside_world_scanner_finds_what_it_should() {
    assert_eq!(outside_world("let now = std::time::SystemTime::now();"), ["SystemTime"]);
    assert_eq!(outside_world("use std::fs::File;"), ["std::fs"]);
    assert_eq!(outside_world("println!(\"{pin}\");"), ["println!"]);
    assert!(outside_world("let status = InstantStatus::of(account, id);").is_empty());
    assert!(outside_world("use crate::dialog::Dialog; eprint!(); operand::x").len() == 1);
    let text = "use std::net::TcpStream;\n// std::fs in a comment\n#[cfg(test)]\nmod tests {\n    use std::fs;\n}\n";
    let lines: Vec<_> = code_lines(text).into_iter().map(|(number, _, _)| number).collect();
    assert_eq!(lines, [1, 3], "comments and the test module are left out");
}

#[test]
fn the_reference_scanner_finds_what_it_should() {
    assert_eq!(references("op", 0, "use crate::v3::wire::{RawSegment, Writer};"), ["v3::wire"]);
    assert_eq!(references("op", 0, "let x: crate::types::Pin = y; crate::Error::Busy"), ["types", "error"]);
    let in_macro = "const ID: $crate::types::SegmentId = $crate::v3::segment::X;";
    assert_eq!(references("v3::segment", 0, in_macro), ["types", "v3::segment"]);
    assert!(references("op", 0, "let independent = 1;").is_empty());
}

#[test]
fn the_reference_scanner_resolves_super_level_by_level() {
    // From a top-level module, `super` is the crate root.
    assert_eq!(references("dialog", 0, "use super::op::Balance;"), ["op"]);
    assert_eq!(references("types", 0, "fn f(x: super::client::Session) {}"), ["client"]);
    // From a module below `v3`, `super` is `v3`.
    assert_eq!(references("v3::wire", 0, "use super::segment::Segment;"), ["v3::segment"]);
    // Two levels up from a nested file, and from an inline module of it.
    assert_eq!(
        references("v3::segment::field::writer", 0, "use super::super::EncodeError;"),
        ["v3::segment::EncodeError"]
    );
    assert_eq!(references("dialog", 1, "use super::super::op::Balance;"), ["op"]);
    // A chain that climbs out of a nested module is not taken
    // for a sibling of the module itself.
    assert_eq!(references("v3::wire::parse", 0, "use super::super::super::op::Balance;"), ["op"]);
    // Items of the file itself, as test modules import them, are no references.
    assert!(references("transport", 1, "use super::{Delivery, Error, Kind};").is_empty());
    assert!(references("dialog", 1, "use super::*;").is_empty());
}

#[test]
fn every_layer_violation_would_be_found() {
    let upward = |module: &str, line: &str| {
        let own = layer(module).unwrap();
        references(module, 0, line).iter().any(|target| {
            let other = layer(target).unwrap();
            if own == 0 { other != 0 } else { other > own }
        })
    };
    assert!(upward("dialog", "use crate::op::Balance;"));
    assert!(upward("security", "use crate::dialog::Dialog;"));
    assert!(upward("v3::wire", "use crate::v3::segment::Segment;"));
    assert!(upward("types", "use crate::state::AccessState;"));
    assert!(upward("feedback", "use super::error::Error;"));
    assert!(upward("v3::wire::parse", "use super::super::super::dialog::Dialog;"));
    assert!(!upward("op", "use crate::dialog::Operation;"));
    assert!(!upward("client", "use crate::driver::Core;"));
    assert!(!upward("compat", "use crate::feedback::ReturnCode;"));
}

#[test]
fn submodules_are_in_the_layer_of_their_parent() {
    assert_eq!(layer("v3::segment::admin"), layer("v3::segment"));
    assert_eq!(layer("dialog::open::anonymous"), layer("dialog"));
    assert_eq!(layer("v3::unlisted"), None);
}
