//! Vanilla's world generation random number generators, bit for bit: `LegacyRandomSource`
//! (java.util.Random), `XoroshiroRandomSource` (Xoroshiro128++), their positional forks and
//! `WorldgenRandom`'s seeding helpers.

/// `RandomSupport.mixStafford13`.
#[inline]
pub fn mix_stafford13(mut z: i64) -> i64 {
    z = (z ^ ((z as u64) >> 30) as i64).wrapping_mul(-4658895280553007687);
    z = (z ^ ((z as u64) >> 27) as i64).wrapping_mul(-7723592293110705685);
    z ^ ((z as u64) >> 31) as i64
}

const GOLDEN_RATIO_64: i64 = -7046029254386353131;
const SILVER_RATIO_64: i64 = 7640891576956012809;

/// `RandomSupport.upgradeSeedTo128bit`.
pub fn upgrade_seed(seed: i64) -> (i64, i64) {
    let lo = seed ^ SILVER_RATIO_64;
    let hi = lo.wrapping_add(GOLDEN_RATIO_64);
    (mix_stafford13(lo), mix_stafford13(hi))
}

/// The 128-bit start of a random sequence (`RandomSequence.createSequence`): the seed, mixed
/// with the sequence's name if it counts.
pub fn sequence_seed(seed: i64, name: Option<&str>) -> (i64, i64) {
    let lo = seed ^ SILVER_RATIO_64;
    let hi = lo.wrapping_add(GOLDEN_RATIO_64);
    let (a, b) = name.map_or((0, 0), seed_from_hash);
    (mix_stafford13(lo ^ a), mix_stafford13(hi ^ b))
}

/// `RandomSupport.seedFromHashOf`: the MD5 of the string as two big-endian longs.
pub fn seed_from_hash(name: &str) -> (i64, i64) {
    let h = crate::java::packets::md5(name.as_bytes());
    (i64::from_be_bytes(h[..8].try_into().unwrap()), i64::from_be_bytes(h[8..].try_into().unwrap()))
}

/// Java's `String.hashCode`.
pub fn java_string_hash(s: &str) -> i32 {
    let mut h: i32 = 0;
    for c in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(c as i32);
    }
    h
}

/// `Mth.getSeed(x, y, z)`.
#[inline]
pub fn pos_seed(x: i32, y: i32, z: i32) -> i64 {
    let mut seed = (x.wrapping_mul(3129871) as i64) ^ (z as i64).wrapping_mul(116129781) ^ y as i64;
    seed = seed.wrapping_mul(seed).wrapping_mul(42317861).wrapping_add(seed.wrapping_mul(11));
    seed >> 16
}

#[derive(Clone, Copy, Debug)]
pub struct Xoroshiro {
    lo: i64,
    hi: i64,
}

impl Xoroshiro {
    pub fn new(lo: i64, hi: i64) -> Self {
        if lo | hi == 0 { Self { lo: GOLDEN_RATIO_64, hi: SILVER_RATIO_64 } } else { Self { lo, hi } }
    }
    #[inline]
    pub fn next_long(&mut self) -> i64 {
        let s0 = self.lo;
        let mut s1 = self.hi;
        let result = s0.wrapping_add(s1).rotate_left(17).wrapping_add(s0);
        s1 ^= s0;
        self.lo = s0.rotate_left(49) ^ s1 ^ (s1 << 21);
        self.hi = s1.rotate_left(28);
        result
    }
}

/// A vanilla `RandomSource`: either the legacy LCG or Xoroshiro, with its own gaussian state.
#[cfg(test)]
thread_local! {
    /// Tests: print every bit draw (`next(bits)`) while set.
    pub static TRACE_RNG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Clone, Debug)]
pub struct Random {
    kind: Kind,
    next_gaussian: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Legacy(u64),
    Xoro(Xoroshiro),
    /// `new WorldgenRandom(new XoroshiroRandomSource(..))`: a `LegacyRandomSource` whose
    /// `next(bits)` takes the top bits of the Xoroshiro's `nextLong`, so every method uses
    /// the bit-based (java.util.Random style) algorithms.
    BitXoro(Xoroshiro),
}

const LCG_MASK: u64 = (1 << 48) - 1;

impl Random {
    /// `new LegacyRandomSource(seed)` (also `WorldgenRandom`).
    pub fn legacy(seed: i64) -> Self {
        Self { kind: Kind::Legacy((seed as u64 ^ 0x5DEECE66D) & LCG_MASK), next_gaussian: None }
    }
    /// `new XoroshiroRandomSource(seed)`.
    pub fn xoroshiro(seed: i64) -> Self {
        let (lo, hi) = upgrade_seed(seed);
        Self::xoroshiro128(lo, hi)
    }
    /// `new XoroshiroRandomSource(lo, hi)`.
    pub fn xoroshiro128(lo: i64, hi: i64) -> Self {
        Self { kind: Kind::Xoro(Xoroshiro::new(lo, hi)), next_gaussian: None }
    }
    /// Where a Xoroshiro source is now (`XoroshiroRandomSource.CODEC`).
    pub fn xoroshiro_state(&self) -> Option<(i64, i64)> {
        match self.kind {
            Kind::Xoro(x) => Some((x.lo, x.hi)),
            _ => None,
        }
    }
    /// Where any source is now, for `resumed`.
    pub fn state(&self) -> Vec<i64> {
        match self.kind {
            Kind::Xoro(x) | Kind::BitXoro(x) => vec![x.lo, x.hi],
            Kind::Legacy(s) => vec![s as i64],
        }
    }
    /// A Xoroshiro or legacy source that goes on from a `state`.
    pub fn resumed(state: &[i64]) -> Option<Self> {
        let kind = match *state {
            [lo, hi] => Kind::Xoro(Xoroshiro { lo, hi }),
            [s] => Kind::Legacy(s as u64 & LCG_MASK),
            _ => return None,
        };
        Some(Self { kind, next_gaussian: None })
    }
    /// `new WorldgenRandom(new XoroshiroRandomSource(seed))`, the feature decoration random.
    pub fn worldgen_xoro(seed: i64) -> Self {
        let (lo, hi) = upgrade_seed(seed);
        Self { kind: Kind::BitXoro(Xoroshiro::new(lo, hi)), next_gaussian: None }
    }
    /// `WorldgenRandom.Algorithm.newInstance`.
    pub fn new(legacy: bool, seed: i64) -> Self {
        if legacy { Self::legacy(seed) } else { Self::xoroshiro(seed) }
    }

    pub fn set_seed(&mut self, seed: i64) {
        match self.kind {
            Kind::Legacy(_) => self.kind = Kind::Legacy((seed as u64 ^ 0x5DEECE66D) & LCG_MASK),
            Kind::Xoro(_) => {
                let (lo, hi) = upgrade_seed(seed);
                self.kind = Kind::Xoro(Xoroshiro::new(lo, hi));
            }
            Kind::BitXoro(_) => {
                // WorldgenRandom.setSeed only reseeds the wrapped source: its own gaussian
                // state carries over.
                let (lo, hi) = upgrade_seed(seed);
                self.kind = Kind::BitXoro(Xoroshiro::new(lo, hi));
                return;
            }
        }
        self.next_gaussian = None;
    }

    #[inline]
    fn next_bits(&mut self, bits: u32) -> i32 {
        let v = match &mut self.kind {
            Kind::Legacy(s) => {
                *s = s.wrapping_mul(0x5DEECE66D).wrapping_add(11) & LCG_MASK;
                ((*s as i64) >> (48 - bits)) as i32
            }
            Kind::Xoro(x) | Kind::BitXoro(x) => ((x.next_long() as u64) >> (64 - bits)) as i32,
        };
        #[cfg(test)]
        if TRACE_RNG.with(|t| t.get()) {
            eprintln!("RNG {bits} {v}");
        }
        v
    }

    #[inline]
    pub fn next_int(&mut self) -> i32 {
        match &mut self.kind {
            Kind::Legacy(_) | Kind::BitXoro(_) => self.next_bits(32),
            Kind::Xoro(x) => x.next_long() as i32,
        }
    }

    /// `nextInt(bound)`; the bound must be positive.
    pub fn next_int_bound(&mut self, bound: i32) -> i32 {
        debug_assert!(bound > 0);
        match &mut self.kind {
            Kind::Legacy(_) | Kind::BitXoro(_) => {
                if bound & (bound - 1) == 0 {
                    return ((bound as i64 * self.next_bits(31) as i64) >> 31) as i32;
                }
                loop {
                    let sample = self.next_bits(31);
                    let modulo = sample % bound;
                    if sample.wrapping_sub(modulo).wrapping_add(bound - 1) >= 0 {
                        return modulo;
                    }
                    if bound < 0 {
                        // (Far below zero, no number would ever do.)
                        return 0;
                    }
                }
            }
            Kind::Xoro(x) => {
                let mut bits = x.next_long() as u32 as u64;
                let mut mul = bits * bound as u64;
                let mut frac = mul & 0xFFFF_FFFF;
                if frac < bound as u64 {
                    let start = ((!bound).wrapping_add(1) as u32 % bound as u32) as u64;
                    while frac < start {
                        bits = x.next_long() as u32 as u64;
                        mul = bits * bound as u64;
                        frac = mul & 0xFFFF_FFFF;
                    }
                }
                (mul >> 32) as i32
            }
        }
    }

    /// `RandomSource.nextIntBetweenInclusive`.
    pub fn next_int_between(&mut self, min: i32, max: i32) -> i32 {
        self.next_int_bound(max - min + 1) + min
    }

    pub fn next_long(&mut self) -> i64 {
        match &mut self.kind {
            Kind::Legacy(_) | Kind::BitXoro(_) => {
                let upper = self.next_bits(32) as i64;
                let lower = self.next_bits(32) as i64;
                (upper << 32).wrapping_add(lower)
            }
            Kind::Xoro(x) => x.next_long(),
        }
    }

    pub fn next_bool(&mut self) -> bool {
        match &mut self.kind {
            Kind::Legacy(_) | Kind::BitXoro(_) => self.next_bits(1) != 0,
            Kind::Xoro(x) => x.next_long() & 1 != 0,
        }
    }

    pub fn next_float(&mut self) -> f32 {
        self.next_bits(24) as f32 * 5.9604645E-8
    }

    pub fn next_double(&mut self) -> f64 {
        const UNIT: f64 = 1.1102230246251565E-16; // 2^-53
        match &mut self.kind {
            Kind::Legacy(_) | Kind::BitXoro(_) => {
                let upper = self.next_bits(26) as i64;
                let lower = self.next_bits(27) as i64;
                ((upper << 27) + lower) as f64 * UNIT
            }
            Kind::Xoro(x) => ((x.next_long() as u64) >> 11) as f64 * UNIT,
        }
    }

    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(g) = self.next_gaussian.take() {
            return g;
        }
        loop {
            let x = 2.0 * self.next_double() - 1.0;
            let y = 2.0 * self.next_double() - 1.0;
            let r = x * x + y * y;
            if r < 1.0 && r != 0.0 {
                let m = (-2.0 * r.ln() / r).sqrt();
                self.next_gaussian = Some(y * m);
                return x * m;
            }
        }
    }

    pub fn consume(&mut self, n: usize) {
        for _ in 0..n {
            match &mut self.kind {
                Kind::Legacy(_) | Kind::BitXoro(_) => {
                    self.next_bits(32);
                }
                Kind::Xoro(x) => {
                    x.next_long();
                }
            }
        }
    }

    pub fn fork(&mut self) -> Random {
        match &mut self.kind {
            Kind::Legacy(_) => Random::legacy(self.next_long()),
            Kind::BitXoro(x) => {
                let lo = x.next_long();
                let hi = x.next_long();
                Random::xoroshiro128(lo, hi)
            }
            Kind::Xoro(_) => {
                let lo = self.next_long();
                let hi = self.next_long();
                Random::xoroshiro128(lo, hi)
            }
        }
    }

    pub fn fork_positional(&mut self) -> Positional {
        match &mut self.kind {
            Kind::Legacy(_) => Positional::Legacy(self.next_long()),
            Kind::BitXoro(x) => {
                let lo = x.next_long();
                let hi = x.next_long();
                Positional::Xoro(lo, hi)
            }
            Kind::Xoro(_) => {
                let lo = self.next_long();
                let hi = self.next_long();
                Positional::Xoro(lo, hi)
            }
        }
    }

    pub fn is_legacy(&self) -> bool {
        matches!(self.kind, Kind::Legacy(_))
    }

    // ---- WorldgenRandom seeding (only meaningful on legacy / worldgen randoms) ----

    /// `WorldgenRandom.setDecorationSeed`; returns the decoration seed.
    pub fn set_decoration_seed(&mut self, level_seed: i64, min_x: i32, min_z: i32) -> i64 {
        self.set_seed(level_seed);
        let x = self.next_long() | 1;
        let z = self.next_long() | 1;
        let seed = (min_x as i64).wrapping_mul(x).wrapping_add((min_z as i64).wrapping_mul(z)) ^ level_seed;
        self.set_seed(seed);
        seed
    }

    /// `WorldgenRandom.setFeatureSeed`.
    pub fn set_feature_seed(&mut self, decoration_seed: i64, index: i32, step: i32) {
        let seed = decoration_seed.wrapping_add(index as i64).wrapping_add(10000i64.wrapping_mul(step as i64));
        self.set_seed(seed);
    }

    /// `WorldgenRandom.setLargeFeatureSeed`.
    pub fn set_large_feature_seed(&mut self, seed: i64, cx: i32, cz: i32) {
        self.set_seed(seed);
        let a = self.next_long();
        let b = self.next_long();
        let s = (cx as i64).wrapping_mul(a) ^ (cz as i64).wrapping_mul(b) ^ seed;
        self.set_seed(s);
    }

    /// `WorldgenRandom.setLargeFeatureWithSalt`.
    pub fn set_large_feature_with_salt(&mut self, level_seed: i64, x: i32, z: i32, salt: i32) {
        let s = (x as i64)
            .wrapping_mul(341873128712)
            .wrapping_add((z as i64).wrapping_mul(132897987541))
            .wrapping_add(level_seed)
            .wrapping_add(salt as i64);
        self.set_seed(s);
    }

    /// `WorldgenRandom.seedSlimeChunk`.
    pub fn seed_slime_chunk(cx: i32, cz: i32, level_seed: i64, salt: i64) -> Random {
        Random::legacy(
            level_seed
                .wrapping_add(cx.wrapping_mul(cx).wrapping_mul(4987142) as i64)
                .wrapping_add(cx.wrapping_mul(5947611) as i64)
                .wrapping_add((cz.wrapping_mul(cz) as i64).wrapping_mul(4392871))
                .wrapping_add(cz.wrapping_mul(389711) as i64)
                ^ salt,
        )
    }
}

/// `PositionalRandomFactory`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Positional {
    Legacy(i64),
    Xoro(i64, i64),
}

impl Positional {
    pub fn at(&self, x: i32, y: i32, z: i32) -> Random {
        let p = pos_seed(x, y, z);
        match *self {
            Positional::Legacy(s) => Random::legacy(p ^ s),
            Positional::Xoro(lo, hi) => Random::xoroshiro128(p ^ lo, hi),
        }
    }
    /// `at(x, y, z).next_float()`.
    #[inline]
    pub fn first_float(&self, x: i32, y: i32, z: i32) -> f32 {
        match *self {
            Positional::Xoro(lo, hi) => (Xoroshiro::new(pos_seed(x, y, z) ^ lo, hi).next_long() as u64 >> 40) as f32 * 5.9604645E-8,
            Positional::Legacy(_) => self.at(x, y, z).next_float(),
        }
    }
    pub fn from_hash(&self, name: &str) -> Random {
        match *self {
            Positional::Legacy(s) => Random::legacy(java_string_hash(name) as i64 ^ s),
            Positional::Xoro(lo, hi) => {
                let (a, b) = seed_from_hash(name);
                Random::xoroshiro128(a ^ lo, b ^ hi)
            }
        }
    }
    pub fn from_seed(&self, seed: i64) -> Random {
        match *self {
            Positional::Legacy(_) => Random::legacy(seed),
            Positional::Xoro(lo, hi) => Random::xoroshiro128(seed ^ lo, seed ^ hi),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Lines "label value" of a GenDump output file, if it exists (`/tmp/gd/<name>`).
    pub fn dump(name: &str) -> Option<Vec<(String, String)>> {
        let s = std::fs::read_to_string(format!("/tmp/gd/{name}")).ok()?;
        Some(
            s.lines()
                .filter_map(|l| {
                    let (a, b) = l.rsplit_once(' ')?;
                    Some((a.to_string(), b.to_string()))
                })
                .collect(),
        )
    }

    #[test]
    fn matches_vanilla() {
        let Some(d) = dump("rng.txt") else { return };
        let mut got: Vec<String> = Vec::new();
        let mut x = Random::xoroshiro(12345);
        got.extend((0..8).map(|_| x.next_long().to_string()));
        got.extend((0..8).map(|_| x.next_int_bound(100).to_string()));
        got.extend((0..8).map(|_| format!("{:x}", x.next_float().to_bits())));
        got.extend((0..8).map(|_| format!("{:x}", x.next_double().to_bits())));
        got.extend((0..4).map(|_| format!("{:x}", x.next_gaussian().to_bits())));
        let pf = Random::xoroshiro(12345).fork_positional();
        got.push(pf.from_hash("minecraft:terrain").next_long().to_string());
        got.push(pf.from_hash("octave_-7").next_long().to_string());
        got.push(pf.at(12, -40, 99999).next_long().to_string());
        got.push(pf.from_seed(77).next_long().to_string());
        let mut l = Random::legacy(12345);
        got.extend((0..8).map(|_| l.next_long().to_string()));
        got.extend((0..8).map(|_| l.next_int_bound(100).to_string()));
        got.extend((0..8).map(|_| format!("{:x}", l.next_double().to_bits())));
        let lp = Random::legacy(12345).fork_positional();
        got.push(lp.from_hash("minecraft:terrain").next_long().to_string());
        got.push(lp.at(-5, 70, 3).next_long().to_string());
        assert_eq!(got.len(), d.len());
        for (i, (g, (label, want))) in got.iter().zip(&d).enumerate() {
            assert_eq!(g, want, "line {i} ({label})");
        }
    }
}
