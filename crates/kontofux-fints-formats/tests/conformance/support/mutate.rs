//! Deterministic mutations of the vectors, for the robustness tests that
//! complement fuzzing in a normal test run (`fuzz/` at the repository root
//! has the coverage-guided targets): bit flips, inserted, deleted and
//! overwritten bytes (the characters of the formats' syntax made frequent),
//! truncation, and splices of a piece of another vector. SplitMix64 with
//! fixed seeds: every run checks the same cases.

use std::path::Path;

/// A deterministic source of mutations.
struct Generator(u64);

impl Generator {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..bound` (`bound > 0`).
    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

/// `count` mutants of every input of `corpus`, each one to four mutations
/// away from its original.
pub fn mutants(corpus: &[Vec<u8>], seed: u64, count: usize) -> Vec<Vec<u8>> {
    let mut generator = Generator(seed);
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

fn mutate(generator: &mut Generator, bytes: &mut Vec<u8>, corpus: &[Vec<u8>]) {
    const SPECIAL: &[u8] = b"<>/=\"&;:'-+?{}\r\n0123456789CDRV ";
    let at = generator.below(bytes.len() + 1);
    let special = SPECIAL[generator.below(SPECIAL.len())];
    match generator.below(6) {
        0 if at < bytes.len() => bytes[at] ^= 1 << generator.below(8),
        1 => bytes.insert(at, if generator.below(2) == 0 { special } else { generator.next() as u8 }),
        2 if at < bytes.len() => drop(bytes.remove(at)),
        3 if at < bytes.len() => bytes[at] = special,
        4 => bytes.truncate(at),
        _ => {
            let donor = &corpus[generator.below(corpus.len())];
            let start = generator.below(donor.len() + 1);
            let end = start + generator.below(donor.len() - start + 1).min(512);
            bytes.splice(at..at, donor[start..end].iter().copied());
        }
    }
}

/// Every vector below `directory` (recursively), in a fixed order.
pub fn files(directory: &Path) -> Vec<Vec<u8>> {
    let mut paths = Vec::new();
    collect(directory, &mut paths);
    paths.sort();
    assert!(!paths.is_empty(), "no vectors below {}", directory.display());
    paths.iter().map(|path| std::fs::read(path).unwrap()).collect()
}

fn collect(directory: &Path, paths: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, paths);
        } else if path.file_name().is_some_and(|name| !name.to_string_lossy().starts_with('.')) {
            paths.push(path);
        }
    }
}
