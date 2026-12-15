//! `java.util.Random`, which ELK seeds per graph. GWT's emulation in elkjs
//! yields the same sequence as the JDK.

/// The JDK's 48-bit linear congruential generator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct JavaRandom {
    seed: i64,
}

const MULTIPLIER: i64 = 0x5_DEEC_E66D;
const ADDEND: i64 = 0xB;
const MASK: i64 = (1 << 48) - 1;

impl JavaRandom {
    /// `new Random(seed)`.
    pub fn new(seed: i64) -> Self {
        JavaRandom {
            seed: (seed ^ MULTIPLIER) & MASK,
        }
    }

    #[cfg(test)]
    /// A generator whose internal (already scrambled) state is `state`, as the
    /// step oracle records it.
    pub fn from_state(state: i64) -> Self {
        JavaRandom { seed: state & MASK }
    }

    #[cfg(test)]
    /// The internal state, for the step oracle.
    pub fn state(&self) -> i64 {
        self.seed
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(MULTIPLIER).wrapping_add(ADDEND)) & MASK;
        (self.seed >> (48 - bits)) as i32
    }

    #[cfg(test)]
    /// `nextInt()`.
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    /// `nextInt(bound)`.
    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "bound must be positive");
        if bound & -bound == bound {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits - val + (bound - 1) >= 0 {
                return val;
            }
        }
    }

    /// `nextLong()`.
    pub fn next_long(&mut self) -> i64 {
        ((self.next(32) as i64) << 32).wrapping_add(self.next(32) as i64)
    }

    /// `nextBoolean()`.
    pub fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }

    /// `nextFloat()`, as a double like in elkjs.
    pub fn next_float(&mut self) -> f64 {
        self.next(24) as f64 / (1 << 24) as f64
    }

    /// `nextDouble()`.
    pub fn next_double(&mut self) -> f64 {
        let hi = (self.next(26) as i64) << 27;
        (hi + self.next(27) as i64) as f64 * (1.0 / (1i64 << 53) as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::JavaRandom;

    #[test]
    fn matches_the_jdk_sequence() {
        // new Random(1): nextInt() = -1155869325, nextInt(10) = 8 (then), ...
        let mut r = JavaRandom::new(1);
        assert_eq!(r.next_int(), -1155869325);
        assert_eq!(r.next_int(), 431529176);
        let mut r = JavaRandom::new(1);
        assert_eq!(r.next_double(), 0.7308781907032909);
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int_bounded(10), 0);
        assert_eq!(r.next_int_bounded(10), 3);
    }
}
