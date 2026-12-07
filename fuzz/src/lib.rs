//! Helpers shared by the fuzz targets: the fixed world of the golden
//! exchanges (`crates/kontofux-fints/tests/vectors/README.md`), a patch
//! format that turns fuzz input into a variation of a known-good value, and
//! the bounds every target checks.
//!
//! The golden prefixes of a target (the exchanges before the one that is
//! fuzzed) are deterministic: if one of them fails, the harness is out of
//! date with the vectors, and the target panics on purpose so that the
//! breakage cannot go unnoticed as "no crash found".

#![forbid(unsafe_code)]

/// The bytes of a vector file under `crates/kontofux-fints/tests/vectors/`,
/// embedded at compile time (no copy of the vectors in this crate).
macro_rules! vector {
    ($path:literal) => {
        ::std::include_bytes!(::std::concat!(
            ::std::env!("CARGO_MANIFEST_DIR"),
            "/../crates/kontofux-fints/tests/vectors/",
            $path
        ))
        .as_slice()
    };
}

pub mod companions;
pub mod engine;
pub mod formats;
pub mod persisted;
pub mod prepared;
pub mod rah;
pub mod world;
pub mod writer;

/// Fuzz input that varies a known-good value: the first byte chooses what
/// is varied (`selector`), bit 7 of it whether `rest` replaces the value
/// (`Raw`) or patches it (`Patch`, see [`apply_patch`]).
pub struct Input<'a> {
    /// The selector without the mode bit.
    pub selector: u8,
    /// How `rest` is used.
    pub mode: Mode,
    /// The input after the first byte.
    pub rest: &'a [u8],
}

/// How the bytes after the selector are used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The bytes themselves: libFuzzer mutates seeds directly.
    Raw,
    /// A patch of the known-good value ([`apply_patch`]).
    Patch,
}

impl<'a> Input<'a> {
    /// Splits fuzz input; `None` for empty input.
    pub fn split(data: &'a [u8]) -> Option<Self> {
        let (&first, rest) = data.split_first()?;
        let mode = if first & 0x80 == 0 { Mode::Raw } else { Mode::Patch };
        Some(Self { selector: first & 0x7F, mode, rest })
    }

    /// The value to feed: `rest` itself, or `base` patched with it.
    pub fn bytes(&self, base: &[u8]) -> Vec<u8> {
        match self.mode {
            Mode::Raw => self.rest.to_vec(),
            Mode::Patch => apply_patch(base, self.rest),
        }
    }
}

/// Applies a patch to `base`: the patch is a sequence of 4-byte edits
/// `[operation, offset high, offset low, value]`; the offset is taken
/// modulo the current length plus one, the operation modulo 4: overwrite
/// the byte, insert `value`, delete the byte, or truncate. A trailing
/// partial edit is ignored. The result is at most `base.len() +
/// patch.len() / 4` bytes long.
pub fn apply_patch(base: &[u8], patch: &[u8]) -> Vec<u8> {
    let mut bytes = base.to_vec();
    for edit in patch.chunks_exact(4) {
        let [operation, high, low, value] = [edit[0], edit[1], edit[2], edit[3]];
        let offset = usize::from(u16::from_be_bytes([high, low])) % (bytes.len() + 1);
        match operation % 4 {
            0 => {
                if let Some(byte) = bytes.get_mut(offset) {
                    *byte = value;
                }
            }
            1 => bytes.insert(offset, value),
            2 => {
                if offset < bytes.len() {
                    bytes.remove(offset);
                }
            }
            _ => bytes.truncate(offset),
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_overwrites_inserts_deletes_and_truncates() {
        let base = b"abcdef";
        assert_eq!(apply_patch(base, &[0, 0, 1, b'X']), b"aXcdef");
        assert_eq!(apply_patch(base, &[1, 0, 0, b'X']), b"Xabcdef");
        assert_eq!(apply_patch(base, &[2, 0, 5, 0]), b"abcde");
        assert_eq!(apply_patch(base, &[3, 0, 2, 0]), b"ab");
        assert_eq!(apply_patch(base, &[0, 0, 1]), base);
    }
}

#[cfg(test)]
mod harness {
    use super::engine::Stage;
    use super::persisted::Kind;

    #[test]
    fn every_stage_runs_its_golden_answer() {
        for stage in Stage::ALL {
            assert!(stage.run(stage.golden_answer()), "{stage:?}");
        }
    }

    #[test]
    fn the_known_good_prepared_order_reads_back() {
        use kontofux_fints_banking::ops::{CreditTransfer, ScheduledTransfer};
        assert!(super::prepared::read::<CreditTransfer>(super::prepared::golden()));
        assert!(!super::prepared::read::<ScheduledTransfer>(super::prepared::golden()), "another kind");
    }

    #[test]
    fn every_persisted_kind_loads_its_base() {
        for kind in Kind::ALL {
            assert!(kind.load(kind.base()), "{kind:?}");
        }
    }
}
