//! Chunk column storage, keyed by Java block-state ids (the canonical id space; Bedrock
//! ids are derived through a lookup table at encode time).

use crate::data::generated as ids;

pub const SECTIONS: usize = 24;

#[derive(Clone)]
pub enum Section {
    /// Every block in the 16³ section is the same state (the common case: air, stone…).
    Uniform(u16),
    /// Full storage, index = (y << 8) | (z << 4) | x.
    Full(Box<[u16; 4096]>),
}

impl Section {
    #[inline]
    pub fn get(&self, i: usize) -> u16 {
        match self {
            Section::Uniform(s) => *s,
            Section::Full(b) => b[i],
        }
    }

    pub fn set(&mut self, i: usize, v: u16) {
        match self {
            Section::Uniform(s) if *s == v => {}
            Section::Uniform(s) => {
                let mut b = Box::new([*s; 4096]);
                b[i] = v;
                *self = Section::Full(b);
            }
            Section::Full(b) => {
                b[i] = v;
                if b.iter().all(|&x| x == v) {
                    *self = Section::Uniform(v);
                }
            }
        }
    }

    /// Distinct states in first-seen order, plus a per-block palette index.
    pub fn palette(&self) -> (Vec<u16>, Option<Box<[u16; 4096]>>) {
        match self {
            Section::Uniform(s) => (vec![*s], None),
            Section::Full(b) => {
                let mut pal: Vec<u16> = Vec::new();
                let mut idx = Box::new([0u16; 4096]);
                for (i, &s) in b.iter().enumerate() {
                    let p = match pal.iter().position(|&x| x == s) {
                        Some(p) => p,
                        None => {
                            pal.push(s);
                            pal.len() - 1
                        }
                    };
                    idx[i] = p as u16;
                }
                (pal, Some(idx))
            }
        }
    }

    pub fn non_air(&self) -> u16 {
        match self {
            Section::Uniform(s) => {
                if is_air(*s) {
                    0
                } else {
                    4096
                }
            }
            Section::Full(b) => b.iter().filter(|&&s| !is_air(s)).count() as u16,
        }
    }
}

#[inline]
pub fn is_air(s: u16) -> bool {
    s == ids::AIR
}

#[derive(Clone)]
pub struct Chunk {
    pub sections: [Section; SECTIONS],
}

impl Chunk {
    pub fn empty() -> Self {
        Self { sections: std::array::from_fn(|_| Section::Uniform(ids::AIR)) }
    }

    /// `y` is relative to the bottom of the world (0..384).
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u16 {
        self.sections[(y >> 4) as usize].get(((y as usize & 15) << 8) | ((z as usize) << 4) | x as usize)
    }

    #[inline]
    pub fn set(&mut self, x: i32, y: i32, z: i32, v: u16) {
        self.sections[(y >> 4) as usize].set(((y as usize & 15) << 8) | ((z as usize) << 4) | x as usize, v)
    }

    /// Highest non-air world Y (absolute), or the world bottom.
    pub fn top_y(&self) -> i32 {
        for y in (0..(SECTIONS as i32 * 16)).rev() {
            for z in 0..16 {
                for x in 0..16 {
                    if !is_air(self.get(x, y, z)) {
                        return y + super::MIN_Y;
                    }
                }
            }
        }
        super::MIN_Y
    }

    /// Per-column heightmap values (height above the world bottom of the first air block).
    pub fn heightmap(&self) -> [u16; 256] {
        let mut out = [0u16; 256];
        // Skip fully-air sections from the top quickly.
        let top_section = (0..SECTIONS).rev().find(|&s| !matches!(self.sections[s], Section::Uniform(a) if is_air(a)));
        let Some(top_section) = top_section else { return out };
        for z in 0..16 {
            for x in 0..16 {
                let mut h = 0;
                for y in (0..((top_section as i32 + 1) * 16)).rev() {
                    if !is_air(self.get(x, y, z)) {
                        h = y + 1;
                        break;
                    }
                }
                out[(z * 16 + x) as usize] = h as u16;
            }
        }
        out
    }

    pub fn highest_non_empty_section(&self) -> Option<usize> {
        (0..SECTIONS).rev().find(|&s| !matches!(self.sections[s], Section::Uniform(a) if is_air(a)))
    }
}

/// The superflat preset: bedrock, two dirt, grass (y = -64..=-61).
pub fn flat_template() -> Chunk {
    let mut c = Chunk::empty();
    let layers = [ids::BEDROCK, ids::DIRT, ids::DIRT, ids::GRASS_BLOCK];
    for (y, &state) in layers.iter().enumerate() {
        for z in 0..16 {
            for x in 0..16 {
                c.set(x, y as i32, z, state);
            }
        }
    }
    c
}
