//! The columns of a chunk's ground while it is made: from the noise (or a plugin) to the blocks the material rules want.
//!
//! What the noise leaves of a column is a few stretches: rock, a cave, rock, water, air. They are kept as such. So
//! nobody has to look through a column again for where its rock ends, and whoever fills it goes from stretch to stretch.

use super::aquifer::AIR;

/// Blocks above each other that are the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    /// How many blocks the column has up to its highest one.
    pub to: i32,
    pub block: u16,
    /// Each of them is a fluid that has to flow once the chunk is live.
    pub flows: bool,
}

/// A column from its lowest block up. What is above the last stretch is air.
#[derive(Default)]
pub struct Column {
    runs: Vec<Run>,
}

impl Column {
    pub fn clear(&mut self) {
        self.runs.clear();
    }

    /// The column goes on with this block up to a height.
    #[inline]
    pub fn up_to(&mut self, to: i32, block: u16, flows: bool) {
        match self.runs.last_mut() {
            Some(last) if last.to >= to => {}
            Some(last) if last.block == block && last.flows == flows => last.to = to,
            None if to <= 0 => {}
            _ => self.runs.push(Run { to, block, flows }),
        }
    }

    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// The same as `blocks`, nothing of which flows.
    pub fn of(&mut self, blocks: &[u16]) {
        self.clear();
        let mut from = 0;
        while let Some(&b) = blocks.get(from) {
            from += alike(&blocks[from..]);
            self.runs.push(Run { to: from as i32, block: b, flows: false });
        }
    }

    /// Changes it block by block: `blocks` is as high as the column can be, and has room for it.
    pub fn change(&mut self, blocks: &mut [u16], with: impl FnOnce(&mut [u16])) {
        blocks.fill(AIR);
        let mut from = 0;
        for r in &self.runs {
            blocks[from..r.to as usize].fill(r.block);
            from = r.to as usize;
        }
        let was = std::mem::take(&mut self.runs);
        with(blocks);
        self.of(blocks);
        if was.iter().any(|r| r.flows) {
            self.flow_as(&was);
        }
    }

    /// What is still the fluid that flowed in `was` flows.
    fn flow_as(&mut self, was: &[Run]) {
        let mut out = Column::default();
        let mut was = was.iter().peekable();
        let mut from = 0;
        for r in &self.runs {
            while from < r.to {
                while was.next_if(|w| w.to <= from).is_some() {}
                let (to, flows) = was.peek().map_or((r.to, false), |w| (w.to.min(r.to), w.flows && w.block == r.block));
                out.up_to(to, r.block, flows);
                from = to;
            }
        }
        *self = out;
    }
}

/// How many blocks from the first on are the same.
fn alike(blocks: &[u16]) -> usize {
    let first = blocks[0];
    let (sixteens, _) = blocks.as_chunks::<16>();
    let whole = |of: &&[u16; 16]| {
        let mut others = 0;
        for &b in *of {
            others |= b ^ first;
        }
        others == 0
    };
    let n = sixteens.iter().take_while(whole).count() * 16;
    n + blocks[n..].iter().take_while(|&&b| b == first).count()
}

#[cfg(test)]
mod tests {
    use super::super::aquifer::SOLID;
    use super::*;

    fn plain(c: &Column, height: usize) -> Vec<(u16, bool)> {
        let mut out = Vec::new();
        for r in c.runs() {
            assert!(r.to as usize > out.len(), "{:?}", c.runs());
            out.resize(r.to as usize, (r.block, r.flows));
        }
        out.resize(height, (AIR, false));
        out
    }

    #[test]
    fn columns_are_what_was_put_into_them() {
        let mut r = fastrand::Rng::with_seed(9);
        let mut room = [7u16; 90];
        for _ in 0..3_000 {
            let odds = [1, 5, 40][r.usize(..3)];
            let mut is = (AIR, false);
            let all: Vec<(u16, bool)> = (0..90)
                .map(|_| {
                    if r.u32(..odds) == 0 {
                        is = [(AIR, false), (SOLID, false), (5, false), (5, true)][r.usize(..4)];
                    }
                    is
                })
                .collect();
            let mut c = Column::default();
            for (i, &(b, flows)) in all.iter().enumerate() {
                c.up_to(i as i32 + 1, b, flows);
            }
            assert_eq!(plain(&c, 90), all);
            assert!(c.runs().windows(2).all(|w| (w[0].block, w[0].flows) != (w[1].block, w[1].flows)));

            // Some of it becomes other blocks; only what is still the same fluid flows on.
            let (a, b) = (r.usize(..90), r.usize(..=90));
            let to = [AIR, SOLID, 5][r.usize(..3)];
            c.change(&mut room, |blocks| blocks[a.min(b)..b].fill(to));
            let mut changed = all.clone();
            for of in &mut changed[a.min(b)..b] {
                *of = (to, of.1 && of.0 == to);
            }
            assert_eq!(plain(&c, 90), changed);

            let blocks: Vec<u16> = all.iter().map(|a| a.0).collect();
            c.of(&blocks);
            assert_eq!(plain(&c, 90), blocks.iter().map(|&b| (b, false)).collect::<Vec<_>>());
        }
    }
}
