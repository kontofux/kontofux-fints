//! Deterministic mutations of known-good inputs, for the robustness tests
//! that complement fuzzing in a normal test run (`fuzz/` at the repository
//! root has the coverage-guided targets): bit flips, inserted, deleted and
//! overwritten bytes (the syntax characters made frequent), truncation, and
//! splices of a piece of another input.

use std::path::Path;

use super::generate::Generator;

/// `count` mutants of every input of `corpus`, each one to four mutations
/// away from its original; the same for every run with the same `seed`.
pub fn mutants(corpus: &[Vec<u8>], seed: u64, count: usize) -> Vec<Vec<u8>> {
    let mut generator = Generator::new(seed);
    let mut mutants = Vec::with_capacity(corpus.len() * count);
    for input in corpus {
        for _ in 0..count {
            let mut mutant = input.clone();
            for _ in 0..=generator.below(4) {
                mutate(&mut generator, &mut mutant, corpus);
            }
            mutants.push(mutant);
        }
    }
    mutants
}

/// The mutants of persisted values twice: as they are, which the envelope's
/// length and checksum refuse, and with length and checksum written anew
/// ("HBCI", kind, format, body length, sections, CRC-32), so that the
/// section readers behind the envelope see the damage too.
pub fn persisted_mutants(corpus: &[Vec<u8>], seed: u64, count: usize) -> Vec<Vec<u8>> {
    mutants(corpus, seed, count).into_iter().flat_map(|mutant| [resealed(&mutant), mutant]).collect()
}

/// `bytes` with the envelope's body length and CRC-32 made to fit.
fn resealed(bytes: &[u8]) -> Vec<u8> {
    let mut sealed = bytes.to_vec();
    if sealed.len() < 15 {
        return sealed;
    }
    let body = u32::try_from(sealed.len() - 15).unwrap_or(u32::MAX);
    sealed[7..11].copy_from_slice(&body.to_be_bytes());
    let covered = sealed.len() - 4;
    let mut crc = u32::MAX;
    for byte in &sealed[..covered] {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    sealed[covered..].copy_from_slice(&(!crc).to_be_bytes());
    sealed
}

/// One mutation of `bytes`.
fn mutate(generator: &mut Generator, bytes: &mut Vec<u8>, corpus: &[Vec<u8>]) {
    const SPECIAL: &[u8] = b"+:'?@0123456789<>/=\"&\r\n:-";
    let at = generator.below(bytes.len() + 1);
    match generator.below(6) {
        0 if at < bytes.len() => bytes[at] ^= 1 << generator.below(8),
        1 => bytes.insert(at, if generator.one_in(2) { *generator.pick(SPECIAL) } else { generator.next_u64() as u8 }),
        2 if at < bytes.len() => drop(bytes.remove(at)),
        3 if at < bytes.len() => bytes[at] = *generator.pick(SPECIAL),
        4 => bytes.truncate(at),
        _ => {
            let donor = generator.pick(corpus);
            let start = generator.below(donor.len() + 1);
            let end = start + generator.below(donor.len() - start + 1).min(256);
            bytes.splice(at..at, donor[start..end].iter().copied());
        }
    }
}

/// Every file below `directory` whose name ends with `suffix`, in a fixed
/// order.
pub fn files(directory: &Path, suffix: &str) -> Vec<Vec<u8>> {
    let mut paths = Vec::new();
    collect(directory, suffix, &mut paths);
    paths.sort();
    assert!(!paths.is_empty(), "no {suffix} files below {}", directory.display());
    paths.iter().map(|path| std::fs::read(path).unwrap()).collect()
}

fn collect(directory: &Path, suffix: &str, paths: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, suffix, paths);
        } else if path.to_string_lossy().ends_with(suffix) {
            paths.push(path);
        }
    }
}
