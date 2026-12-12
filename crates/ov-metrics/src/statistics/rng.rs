//! A small deterministic random number generator: xoshiro256** seeded
//! through SplitMix64, as its authors recommend. Not for cryptography.

/// The generator. The same seed gives the same sequence on every platform
/// and in every version of this crate.
#[derive(Clone, Debug)]
pub struct Rng {
    state: [u64; 4],
}

fn split_mix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut s = seed;
        Self {
            state: [(); 4].map(|()| split_mix(&mut s)),
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.state;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }

    /// Uniform in `[0, 1)`, with 53 random bits.
    pub fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// Uniform in `0..bound`, without bias; 0 for a bound of 0.
    pub fn below(&mut self, bound: usize) -> usize {
        let bound = bound as u64;
        if bound == 0 {
            return 0;
        }
        // Numbers from the incomplete last block would favour small results.
        let surplus = (u64::MAX % bound + 1) % bound;
        loop {
            let value = self.next_u64();
            if value <= u64::MAX - surplus {
                return (value % bound) as usize;
            }
        }
    }

    /// Normally distributed with mean 0 and variance 1 (Box and Muller).
    pub fn normal(&mut self) -> f64 {
        let radius = (-2.0 * (1.0 - self.uniform()).ln()).sqrt();
        radius * (std::f64::consts::TAU * self.uniform()).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_sequences() {
        // SplitMix64 from seed 1234567, the sequence of rosettacode.org
        // ("Pseudo-random numbers/Splitmix64").
        let mut s = 1_234_567;
        let first: Vec<u64> = (0..5).map(|_| split_mix(&mut s)).collect();
        assert_eq!(
            first,
            [
                6_457_827_717_110_365_317,
                3_203_168_211_198_807_973,
                9_817_491_932_198_370_423,
                4_593_380_528_125_082_431,
                16_408_922_859_458_223_821
            ]
        );
        // xoshiro256** from the state 1, 2, 3, 4: 2·5 = 10, rotated by 7
        // 1280, times 9 = 11520; the rest from the BigInt transcription in
        // tests/reference/xoshiro.mjs.
        let mut rng = Rng {
            state: [1, 2, 3, 4],
        };
        let first: Vec<u64> = (0..5).map(|_| rng.next_u64()).collect();
        assert_eq!(
            first,
            [
                11520,
                0,
                1509978240,
                1215971899390074240,
                1216172134540287360,
            ]
        );
    }

    #[test]
    fn numbers_are_spread_as_they_should_be() {
        let mut rng = Rng::new(7);
        let mut seen = [0_u32; 6];
        let (mut sum, mut square) = (0.0, 0.0);
        for _ in 0..60_000 {
            seen[rng.below(6)] += 1;
            let z = rng.normal();
            sum += z;
            square += z * z;
        }
        // Five standard deviations: √(60000·5/36) = 91, 1/√60000 = 0.0041,
        // √(2/60000) = 0.0058.
        assert!(seen.iter().all(|n| n.abs_diff(10_000) < 456), "{seen:?}");
        assert!((sum / 60_000.0).abs() < 0.0205);
        assert!((square / 60_000.0 - 1.0).abs() < 0.029);
        assert_eq!(rng.below(0), 0);
        assert_eq!(rng.below(1), 0);
    }
}
