//! The crate stays self-contained within its family
//! (../kontofux-fints/docs/ARCHITECTURE.md §16.5, §16.6): its manifest inherits
//! nothing from a surrounding workspace, so it builds the same in this
//! repository and as a git dependency; its only path dependencies are
//! sibling crates of the family, each named with a version too, and nothing
//! in it refers to the application the family was first developed in (only
//! the family's own names begin with that application's name), so that it
//! stays a library for any application.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};

/// The dependencies the architecture allows, with whether each is optional:
/// the core for the transport trait, and the TLS stack the design chose
/// (ARCHITECTURE §15.4, §21 item 4). Nothing else: the HTTP exchange is the
/// crate's own.
const ALLOWED: &[(&str, bool)] =
    &[("kontofux-fints", false), ("rustls", false), ("rustls-platform-verifier", false), ("zeroize", false)];

/// For the tests only: the certificates of the local TLS server, and the
/// family's test kit for the transport contract.
const DEVELOPMENT: &[&str] = &["rcgen", "kontofux-fints-testkit", "kontofux-fints"];

/// The development dependencies with a path, without a version so that
/// Cargo drops them when the crate is packaged: the test kit, and the core
/// with its default entropy for the documentation examples.
const FAMILY: &[&str] = &[
    r#"kontofux-fints-testkit = { path = "../kontofux-fints-testkit", features = ["transport-contract"] }"#,
    r#"kontofux-fints = { path = "../kontofux-fints", features = ["getrandom"] }"#,
];

fn crate_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn manifest() -> String {
    fs::read_to_string(crate_dir().join("Cargo.toml")).unwrap()
}

/// The name of the application the family was first developed in (its first
/// consumer), spelled so that this file passes its own check. The family's
/// own names begin with it.
fn application() -> String {
    ["konto", "fux"].concat()
}

/// Whether `text` refers to the application rather than to the family. Every
/// occurrence of the application's name must begin one of the family's own
/// names (`…-fints*` crates, `…_fints*` library paths); anything else (the
/// bare name, the application's own crates such as `…-core`, its application
/// id, data directories or environment variables) refers to the application.
fn names_the_application(text: &str) -> bool {
    let text = text.to_lowercase();
    let name = application();
    text.match_indices(&name).any(|(at, _)| {
        let rest = &text[at + name.len()..];
        // The repository's organisation shares the name: `github.com/<name>/`.
        let organisation = text[..at].ends_with("github.com/") && rest.starts_with('/');
        !rest.starts_with("-fints") && !rest.starts_with("_fints") && !organisation
    })
}

/// The manifest without comments and blank lines.
fn manifest_lines(manifest: &str) -> impl Iterator<Item = &str> {
    manifest.lines().map(|line| line.split('#').next().unwrap().trim()).filter(|line| !line.is_empty())
}

#[test]
fn the_manifest_inherits_nothing_from_a_workspace() {
    let manifest = manifest();
    for line in manifest_lines(&manifest) {
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(!compact.contains("workspace=true"), "inherited from a workspace: {line}");
        assert!(!compact.contains(".workspace"), "inherited from a workspace: {line}");
        assert!(!compact.starts_with("[workspace"), "the crate must not define a workspace: {line}");
    }
    for key in ["name", "version", "edition", "rust-version", "license"] {
        let declared = manifest_lines(&manifest).any(|line| line.starts_with(&format!("{key} = \"")));
        assert!(declared, "`{key}` must be spelled out in the manifest");
    }
}

#[test]
fn the_dependencies_are_the_ones_the_architecture_allows() {
    let manifest = manifest();
    let mut section = "";
    let mut dependencies = Vec::new();
    let mut development = Vec::new();
    for line in manifest_lines(&manifest) {
        if line.starts_with('[') {
            section = line;
            // One plain table holds every dependency, and one those of the
            // tests. A table per dependency or per target would escape the
            // lists below.
            let allowed = ["[dependencies]", "[dev-dependencies]"];
            assert!(!section.contains("dependencies") || allowed.contains(&section), "unexpected table {section}");
        } else if section == "[dev-dependencies]" {
            let (name, specification) = line.split_once('=').unwrap();
            assert!(FAMILY.contains(&line) || !specification.contains("path"), "{line}");
            assert!(!specification.contains("git"), "{line}");
            development.push(name.trim());
        } else if section == "[dependencies]" {
            let (name, specification) = line.split_once('=').unwrap();
            let name = name.trim();
            assert!(
                !specification.contains("git") && !specification.contains("registry"),
                "not from crates.io or the family: {line}"
            );
            let compact: String = specification.chars().filter(|c| !c.is_whitespace()).collect();
            if compact.contains("path=") {
                // Only a sibling of the family, and with a version, which is
                // what a registry and a consumer of the git repository need.
                assert!(compact.contains(&format!("path=\"../{name}\"")), "path outside the family: {line}");
                assert!(name.starts_with("kontofux-fints") && compact.contains("version=\""), "{line}");
            }
            dependencies.push((name, specification.contains("optional = true")));
        }
    }
    assert_eq!(dependencies, ALLOWED);
    assert_eq!(development, DEVELOPMENT);
    assert!(!manifest_lines(&manifest).any(|line| line.starts_with("[build-dependencies")), "no build script");
    assert!(!crate_dir().join("build.rs").exists(), "no build script");
}

fn files_below(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_below(&path, files);
        } else {
            files.push(path);
        }
    }
}

#[test]
fn the_check_tells_the_family_from_the_application() {
    let app = application();
    for family in ["-fints", "_fints::op::Balance", "-fints-banks", "_fints_formats", "-FinTS"] {
        assert!(!names_the_application(&format!("uses {app}{family}")), "{family}");
    }
    for other in ["", "-core", "-gnome", "_dev", ".gresource", "-fin"] {
        assert!(names_the_application(&format!("uses {app}{other}")), "{other}");
    }
    assert!(names_the_application(&format!("io.github.NHoff95.{app}")));
    assert!(names_the_application(&format!("io.github.{app}.{app}")));
    assert!(!names_the_application(&format!("https://github.com/{app}/{app}-fints")));
    assert!(names_the_application(&format!("https://github.com/{app}/{app}")));
    assert!(names_the_application(&format!("{}_TEST_REQUIRE_SANDBOX", app.to_uppercase())));
    assert!(names_the_application(&format!("{app}-fints, {app}-banking")), "one mention is enough");
}

#[test]
fn manifest_and_code_do_not_name_the_application() {
    assert!(!names_the_application(&manifest()), "the manifest names the application");
    let mut files = Vec::new();
    for dir in ["src", "tests", "examples", "data", "docs"] {
        files_below(&crate_dir().join(dir), &mut files);
    }
    assert!(files.len() >= 3, "the sources were not found");
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else { continue };
        assert!(!names_the_application(&text), "{} names the application", file.display());
    }
}
