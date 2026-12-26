//! Whether the biomes of two sections are the same but for how the borders between them fray.
//!
//! Biomes are known by cubes of 4x4x4 blocks. Which block belongs to which is drawn by lot near a border, block
//! by block, so above the land, where the cubes are the same up to the top of the world, no two
//! layers are quite alike. Mojang's Bedrock server does not tell of it: above the highest sub-chunk with
//! blocks in it, each has "the same biomes as the one below". So does Flint, unless there is
//! something else up there (`/fillbiome`, land of plugins).

/// The biomes of a section: those there are, and which of them each block has (y, z, x).
type Biomes = (Vec<u16>, Option<Vec<u16>>);

/// So many blocks of a biome that is only in one of the two are a stray corner of a border, not
/// something put there: half a cube.
const STRAY: usize = 32;

/// Which biomes there are in each cube of 4x4x4 blocks: a bit for each, numbered as in `all`.
fn cubes(s: &Biomes, all: &[u16]) -> [u64; 64] {
    let bits: Vec<u64> = s.0.iter().map(|n| 1 << all.iter().position(|a| a == n).expect("it is one of them")).collect();
    let Some(idx) = &s.1 else { return [bits[0]; 64] };
    let mut out = [0; 64];
    for (i, four) in idx.as_chunks::<4>().0.iter().enumerate() {
        out[i >> 4 & 0x30 | i >> 2 & 0xc | i & 3] |= four.iter().fold(0, |all, &n| all | bits[n as usize]);
    }
    out
}

/// How many blocks have biomes that the other section lacks.
fn alone(s: &Biomes, other: &Biomes) -> usize {
    let new: Vec<bool> = s.0.iter().map(|n| !other.0.contains(n)).collect();
    match &s.1 {
        _ if !new.contains(&true) => 0,
        None => 4096,
        Some(idx) => idx.iter().filter(|&&i| new[i as usize]).count(),
    }
}

/// In every cube of 4x4x4 blocks they have a biome in common, and neither has one that the other lacks.
pub fn alike(a: &Biomes, b: &Biomes) -> bool {
    let mut all = a.0.clone();
    all.extend(b.0.iter().filter(|n| !a.0.contains(n)));
    all.len() <= 64 && cubes(a, &all).iter().zip(&cubes(b, &all)).all(|(a, b)| a & b != 0) && alone(a, b) < STRAY && alone(b, a) < STRAY
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A section in which `f` says the biome of each block (x, y, z).
    fn section(f: impl Fn(usize, usize, usize) -> u16) -> Biomes {
        let mut names = Vec::new();
        let idx = (0..4096).map(|i| {
            let b = f(i & 15, i >> 8, i >> 4 & 15);
            names.iter().position(|&n| n == b).unwrap_or_else(|| { names.push(b); names.len() - 1 }) as u16
        }).collect();
        if names.len() > 1 { (names, Some(idx)) } else { (names, None) }
    }

    #[test]
    fn only_borders_may_fray() {
        // Two borders, frayed by up to two blocks, another way in each section.
        let land = |lot: usize| section(move |x, y, z| {
            let by = (x * 7 + y * 13 + z * 5 + lot * 11) * 2_654_435_761 >> 7 & 3;
            if x + by < 7 { 1 } else if z + by < 11 { 2 } else { 3 }
        });
        let below = land(1);
        assert!(below != land(2) && alike(&below, &land(2)) && alike(&land(2), &below));
        assert!(alike(&below, &below));
        // Somebody filled a cube in the air with another biome, or with one there is beside it.
        let with = |from: usize, to: usize, biome: u16| {
            let l = land(2);
            let r = from..to;
            section(move |x, y, z| if r.contains(&x) && r.contains(&y) && r.contains(&z) { biome } else { l.0[l.1.as_ref().unwrap()[y << 8 | z << 4 | x] as usize] })
        };
        assert!(!alike(&below, &with(8, 12, 9)), "a new one");
        assert!(!alike(&with(8, 12, 9), &below), "one that ends");
        assert!(!alike(&below, &with(8, 16, 1)), "one that is elsewhere below");
        // All of it is another, or one of those that meet.
        let one = |b: u16| section(move |_, _, _| b);
        assert!(!alike(&below, &one(1)) && !alike(&one(1), &below) && !alike(&one(1), &one(2)));
        // A corner of a border that is only there.
        assert!(alike(&one(1), &section(|x, y, z| if x + y + z < 3 { 2 } else { 1 })));
        // The upper half.
        assert!(!alike(&below, &section(|x, y, _| if y > 7 || x < 6 { 1 } else { 2 })));
    }
}
