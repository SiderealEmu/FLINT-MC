//! The order vanilla's scoreboard lists things in. It keeps objectives, teams and score
//! holders in fastutil `Object2ObjectOpenHashMap`s, whose order comes from where each name
//! landed in an open-addressing table: the history of additions and removals decides it,
//! so this replays them on a table of names only (fastutil 8's `put`, `remove`, `rehash`
//! and `shiftKeys`, with Java's `String.hashCode`).

/// One map's names; `PCT` is its load factor in percent (`f`).
#[derive(Clone, Debug)]
pub(in crate::game::sim) struct OpenHashOrder<const PCT: u32> {
    f: f32,
    min_n: usize,
    mask: usize,
    max_fill: usize,
    size: usize,
    keys: Vec<Option<String>>,
}

impl<const PCT: u32> Default for OpenHashOrder<PCT> {
    /// `new Object2ObjectOpenHashMap(16, f)` (also what the constructor without arguments
    /// makes, with a load factor of 0.75).
    fn default() -> Self {
        Self::new(16)
    }
}

impl<const PCT: u32> OpenHashOrder<PCT> {
    /// `new Object2ObjectOpenHashMap(expected, f)`.
    pub fn new(expected: usize) -> Self {
        let f = PCT as f32 / 100.0;
        let n = array_size(expected, f);
        OpenHashOrder { f, min_n: n, mask: n - 1, max_fill: max_fill(n, f), size: 0, keys: vec![None; n] }
    }

    fn find(&self, k: &str) -> Result<usize, usize> {
        let mut pos = mix(java_hash(k)) as usize & self.mask;
        loop {
            match &self.keys[pos] {
                None => return Err(pos),
                Some(c) if c == k => return Ok(pos),
                Some(_) => pos = (pos + 1) & self.mask,
            }
        }
    }

    /// `put` of a name that may be there already.
    pub fn insert(&mut self, k: &str) {
        let Err(pos) = self.find(k) else { return };
        self.keys[pos] = Some(k.to_string());
        self.size += 1;
        if self.size > self.max_fill {
            self.rehash(array_size(self.size + 1, self.f));
        }
    }

    pub fn remove(&mut self, k: &str) {
        let Ok(pos) = self.find(k) else { return };
        self.size -= 1;
        self.shift_keys(pos);
        let n = self.keys.len();
        if n > self.min_n && self.size < self.max_fill / 4 && n > 16 {
            self.rehash(n / 2);
        }
    }

    fn shift_keys(&mut self, mut pos: usize) {
        loop {
            let last = pos;
            pos = (last + 1) & self.mask;
            let curr = loop {
                let Some(curr) = &self.keys[pos] else {
                    self.keys[last] = None;
                    return;
                };
                let slot = mix(java_hash(curr)) as usize & self.mask;
                let stays = if last <= pos { last >= slot || slot > pos } else { last >= slot && slot > pos };
                if stays {
                    break self.keys[pos].take();
                }
                pos = (pos + 1) & self.mask;
            };
            self.keys[last] = curr;
        }
    }

    fn rehash(&mut self, new_n: usize) {
        let mask = new_n - 1;
        let mut keys = vec![None; new_n];
        // Old entries move from the top of the table down.
        for k in self.keys.drain(..).rev().flatten() {
            let mut pos = mix(java_hash(&k)) as usize & mask;
            while keys[pos].is_some() {
                pos = (pos + 1) & mask;
            }
            keys[pos] = Some(k);
        }
        self.keys = keys;
        self.mask = mask;
        self.max_fill = max_fill(new_n, self.f);
    }

    /// The names the way a `for` loop over the map meets them (fastutil's iterators walk
    /// the table from the top down).
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.keys.iter().rev().flatten().map(String::as_str)
    }

    /// The names the way a stream of the map meets them (its spliterator walks up): the
    /// order `scoreboard.dat` saves them in, and `getTrackedPlayers`.
    pub fn stream(&self) -> impl Iterator<Item = &str> {
        self.keys.iter().flatten().map(String::as_str)
    }
}

/// Java's `String.hashCode`.
pub(super) fn java_hash(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))
}

/// fastutil `HashCommon.mix`.
fn mix(x: i32) -> u32 {
    let h = (x as u32).wrapping_mul(0x9E37_79B9);
    h ^ (h >> 16)
}

/// fastutil `HashCommon.arraySize`.
fn array_size(expected: usize, f: f32) -> usize {
    ((expected as f64 / f as f64).ceil() as usize).next_power_of_two().max(2)
}

/// fastutil `HashCommon.maxFill`.
fn max_fill(n: usize, f: f32) -> usize {
    ((n as f64 * f as f64).ceil() as usize).min(n - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Orders a vanilla 26.4.1 server listed (`/team list`) after the same commands.
    #[test]
    fn lists_teams_in_vanilla_order() {
        let mut m = OpenHashOrder::<75>::default();
        for (add, k) in [(true, "lt"), (true, "lu"), (false, "lt"), (false, "lu"), (true, "lz"), (true, "lt"), (true, "lu")] {
            if add { m.insert(k) } else { m.remove(k) }
        }
        assert_eq!(m.iter().collect::<Vec<_>>(), ["lu", "lt", "lz"]);
        m.remove("lt");
        m.remove("lu");
        let names: Vec<String> = (0..40).map(|i| format!("team{i}")).chain(["Alpha", "zz", "x"].map(String::from)).collect();
        for n in &names {
            m.insert(n);
        }
        for n in names[5..30].iter().step_by(3) {
            m.remove(n);
        }
        let want = "team25 team37 x team1 team33 team32 team9 team6 team13 team0 team12 team18 team16 lz team4 team2 team19 team3 team15 \
                    team39 team27 team35 team31 team30 team7 team10 team34 team36 team28 team38 Alpha team24 team21 zz team22";
        assert_eq!(m.iter().collect::<Vec<_>>().join(" "), want);
        // Objectives (a load factor of one half).
        let mut o = OpenHashOrder::<50>::default();
        for k in ["gt", "cb", "cb1", "lo", "lp"] {
            o.insert(k);
        }
        assert_eq!(o.iter().collect::<Vec<_>>(), ["lo", "gt", "lp", "cb", "cb1"]);
    }
}
