//! A seeded generator, so the tests that play one shape against another always
//! run on the same input.

/// A xorshift generator: the same seed always gives the same sequence.
pub struct Lcg(u64);

impl Lcg {
    /// A generator of the sequence of `seed`.
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    /// The next number of the sequence.
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A number below `bound`, and `0` for a bound of `0`.
    pub fn below(&mut self, bound: usize) -> usize {
        if bound == 0 { 0 } else { (self.next() % bound as u64) as usize }
    }
}
