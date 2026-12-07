//! Every message of `tests/vectors` is read strictly, and every segment in
//! it that the crate implements decodes strictly [ARCHITECTURE §14.1]: the
//! golden exchanges rest on these tables.

use std::fs;
use std::path::{Path, PathBuf};

use kontofux_fints::compat::{Conformance, Deviations};
use kontofux_fints::limits::Limits;
use kontofux_fints::v3::segment::{DecodeCx, registry};

use crate::support::wire::{read_message, show};

fn vectors(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            vectors(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "fints") {
            found.push(path);
        }
    }
}

#[test]
fn every_vector_and_every_known_segment_in_it_reads_strictly() {
    let mut files = Vec::new();
    vectors(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors"), &mut files);
    assert!(files.len() > 50, "the vectors were not found");
    let mut failures = Vec::new();
    for file in &files {
        let bytes = fs::read(file).unwrap();
        let mut deviations = Deviations::new();
        let mut decoded = Vec::new();
        let read = read_message(&bytes, &Limits::default(), Conformance::Strict, &mut deviations, |_, incoming| {
            for segment in incoming.segments() {
                let mut deviations = Deviations::new();
                let mut cx = DecodeCx::new(Conformance::Strict, &mut deviations);
                if let Some(Err(error)) = registry::describe(&segment, &mut cx) {
                    decoded.push(format!("{}: {error:?} in {}", file.display(), show(segment.as_bytes())));
                }
                // [ARCHITECTURE §17] the writer contract:
                // decoded, encoded, decoded and encoded again, the bytes
                // are the same canonical form, here the vector's own.
                match registry::round_trip(&segment) {
                    None => {}
                    Some(Ok(canonical)) if canonical == segment.as_bytes() => {}
                    Some(result) => {
                        decoded.push(format!(
                            "{}: round trip {result:?} of {}",
                            file.display(),
                            show(segment.as_bytes())
                        ));
                    }
                }
            }
        });
        match read {
            Ok(()) => failures.extend(decoded),
            Err(error) => failures.push(format!("{}: {error:?}", file.display())),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
