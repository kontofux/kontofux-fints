//! The crate stays self-contained (docs/ARCHITECTURE.md §16.5): its manifest
//! inherits nothing from a surrounding workspace, so it builds the same in
//! this repository, as a git dependency and as a package of its own; it
//! depends on no crate by path, its dependencies are the ones the
//! architecture allows, and nothing in it refers to the application it was first
//! developed in (only the family's own names begin with that application's
//! name), so that it stays a library for any application.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::{Path, PathBuf};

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

/// The one development dependency: the family's test support. It is a path
/// without a version, which Cargo drops when the crate is packaged, so a
/// consumer never sees it.
const TESTKIT: &str = "kontofux-fints-testkit = { path = \"../kontofux-fints-testkit\" }";

/// The one path dependency: the family's leaf crate of value types, named
/// with a version too, which is what a registry and a consumer of the git
/// repository need (docs/API.md §6).
const TYPES: &str = "kontofux-fints-types = { version = \"0.0.0\", path = \"../kontofux-fints-types\" }";

#[test]
fn the_version_constant_is_the_manifest_s() {
    // An application shows the library's version.
    let manifest = manifest();
    let version = manifest_lines(&manifest).find_map(|line| line.strip_prefix("version = \"")).unwrap();
    assert_eq!(Some(kontofux_fints::VERSION), version.strip_suffix('"'));
}

#[test]
fn the_manifest_inherits_nothing_and_has_only_the_family_s_path_dependencies() {
    let manifest = manifest();
    let mut section = "";
    for line in manifest_lines(&manifest) {
        if line.starts_with('[') {
            section = line;
        }
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(!compact.contains("workspace=true"), "inherited from a workspace: {line}");
        assert!(!compact.contains(".workspace"), "inherited from a workspace: {line}");
        let path = compact.starts_with("path=") || compact.contains("{path=") || compact.contains(",path=");
        let family =
            (section == "[dev-dependencies]" && line == TESTKIT) || (section == "[dependencies]" && line == TYPES);
        assert!(!path || family, "{line}");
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
            // One plain table holds every dependency, and one the test
            // support. A table per dependency or per target would escape the
            // lists below.
            let allowed = ["[dependencies]", "[dev-dependencies]"];
            assert!(!section.contains("dependencies") || allowed.contains(&section), "unexpected table {section}");
        } else if section == "[dev-dependencies]" {
            development.push(line);
        } else if section == "[dependencies]" {
            let (name, specification) = line.split_once('=').unwrap();
            assert!(
                !specification.contains("git") && !specification.contains("registry"),
                "not from crates.io: {line}"
            );
            dependencies.push((name.trim(), specification.contains("optional = true")));
        }
    }
    // Two mandatory dependencies; everything else is behind a feature.
    let expected = [("kontofux-fints-types", false), ("zeroize", false), ("getrandom", true), ("serde", true)];
    assert_eq!(dependencies, expected);
    // For the tests only the family's test support.
    assert_eq!(development, [TESTKIT]);
    assert!(!manifest_lines(&manifest).any(|line| line.starts_with("[build-dependencies")), "no build script");
    assert!(!crate_dir().join("build.rs").exists(), "no build script");
}

fn files_below(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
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
    for dir in ["src", "tests", "examples"] {
        files_below(&crate_dir().join(dir), &mut files);
    }
    assert!(files.len() > 25, "the sources were not found");
    for file in files {
        // Vector files are FinTS messages in ISO 8859-1 with binary data.
        let text = String::from_utf8_lossy(&fs::read(&file).unwrap()).into_owned();
        assert!(!names_the_application(&text), "{} names the application", file.display());
    }
}
