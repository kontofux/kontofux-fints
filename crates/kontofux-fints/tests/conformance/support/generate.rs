//! A small deterministic generator for round-trip properties: SplitMix64
//! with fixed seeds, so every run checks the same cases and a failure names
//! its seed. No dependency, no randomness from the environment.

/// A deterministic source of test values.
pub struct Generator {
    state: u64,
}

impl Generator {
    /// A generator for one case.
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// The next 64 pseudo-random bits (SplitMix64).
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..bound` (`bound > 0`).
    pub fn below(&mut self, bound: usize) -> usize {
        (self.next_u64() % bound as u64) as usize
    }

    /// `true` with probability `1 / n`.
    pub fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    /// One element of `choices`.
    pub fn pick<'a, T>(&mut self, choices: &'a [T]) -> &'a T {
        &choices[self.below(choices.len())]
    }

    /// Up to `max` bytes of any value: binary data.
    pub fn bytes(&mut self, max: usize) -> Vec<u8> {
        let len = self.below(max + 1);
        (0..len).map(|_| self.next_u64() as u8).collect()
    }

    /// 1 to `max` bytes of ISO 8859-1 text without control characters, with
    /// the syntax characters `+ : ' ? @` made frequent.
    pub fn text(&mut self, max: usize) -> Vec<u8> {
        const SYNTAX: &[u8] = b"+:'?@";
        let len = 1 + self.below(max);
        (0..len)
            .map(|_| {
                if self.one_in(4) {
                    *self.pick(SYNTAX)
                } else {
                    let byte = 0x20 + self.below(0xFF - 0x20 + 1) as u8;
                    if (0x7F..=0x9F).contains(&byte) { b'x' } else { byte }
                }
            })
            .collect()
    }
}
