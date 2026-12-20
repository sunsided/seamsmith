//! A tiny seeded random number generator, so seeded ops reproduce bit-for-bit everywhere.

/// `SplitMix64`: fast, statistically decent, and fully determined by its seed.
#[derive(Clone, Debug)]
pub struct Rng {
    /// Internal state; advanced by a fixed odd constant per draw.
    state: u64,
}

impl Rng {
    /// A generator whose whole sequence is fixed by `seed`.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// The next 64 uniformly distributed bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A uniform index in `0..n`.
    ///
    /// # Panics
    ///
    /// Panics if `n` is 0.
    pub fn below(&mut self, n: usize) -> usize {
        assert!(n > 0, "empty range");
        let n = n as u64;
        usize::try_from(self.next_u64() % n).expect("value below a usize fits usize")
    }

    /// A uniform float in `0..1`.
    pub fn unit(&mut self) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "24 random bits fit f32 exactly")]
        let f = (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32;
        f
    }
}
