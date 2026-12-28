//! Every piece of code in docs/GUIDE.md is taken from an example that is
//! compiled with the crates, so the guide cannot drift from the API: each
//! code block must occur, line after line, in one of the example sources of
//! the crate family (blank lines aside), so that a block cannot recombine
//! lines of different places.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::Path;

/// The files the guide quotes from, relative to this crate.
const SOURCES: &[&str] = &[
    "examples/setup.rs",
    "examples/statement.rs",
    "examples/transfer.rs",
    "examples/resume.rs",
    "examples/challenges.rs",
    "examples/store.rs",
    "examples/securities.rs",
    "examples/services.rs",
    "examples/support/mod.rs",
    "../kontofux-fints-banking/examples/setup.rs",
    "../kontofux-fints-banking/examples/read.rs",
    "../kontofux-fints-banking/examples/transfer.rs",
    "../kontofux-fints-banking/examples/scheduled.rs",
    "../kontofux-fints-banking/examples/internal.rs",
    "../kontofux-fints-banking/examples/returned.rs",
    "../kontofux-fints-banking/examples/trusted.rs",
    "../kontofux-fints-banking/examples/exemption.rs",
    "../kontofux-fints-banking/examples/services.rs",
    "../kontofux-fints-keys/examples/keyfile.rs",
    // Its crate documentation holds a compiled (`no_run`) example.
    "../kontofux-fints-store-fs/src/lib.rs",
];

/// The lines of a source file as the guide may quote them: without
/// indentation, without the comment marker of a documentation example, and
/// without blank lines and the lines a documentation example hides (`# `).
fn quotable(source: &str) -> Vec<String> {
    source
        .lines()
        .map(|line| line.trim().trim_start_matches("//!").trim().to_owned())
        .filter(|line| !line.is_empty() && !line.starts_with("# "))
        .collect()
}

/// A code block of the guide: the line it starts at and its quotable lines.
type Block = (usize, Vec<String>);

/// The code blocks of the guide.
fn blocks(guide: &str) -> Vec<Block> {
    let (mut blocks, mut current): (Vec<Block>, Option<Block>) = (Vec::new(), None);
    for (number, line) in guide.lines().enumerate() {
        match (&mut current, line.starts_with("```")) {
            (None, true) if line == "```rust" => current = Some((number + 1, Vec::new())),
            (Some(_), true) => blocks.extend(current.take()),
            (Some((_, lines)), false) if !line.trim().is_empty() => lines.push(line.trim().to_owned()),
            _ => {}
        }
    }
    blocks
}

#[test]
fn every_code_block_of_the_guide_comes_from_a_compiled_example() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let guide = fs::read_to_string(root.join("docs/GUIDE.md")).unwrap();
    let sources: Vec<Vec<String>> = SOURCES
        .iter()
        .map(|source| fs::read_to_string(root.join(source)).unwrap_or_else(|error| panic!("{source}: {error}")))
        .map(|text| quotable(&text))
        .collect();

    let blocks = blocks(&guide);
    let missing: Vec<_> = blocks
        .iter()
        .filter(|(_, lines)| !sources.iter().any(|source| source.windows(lines.len()).any(|window| window == lines)))
        .map(|(number, lines)| format!("block at line {number}, starting {:?}", lines.first()))
        .collect();
    assert!(blocks.len() >= 15, "the guide's code blocks were not found");
    assert!(missing.is_empty(), "blocks of the guide that are no part of an example:\n{}", missing.join("\n"));
}
