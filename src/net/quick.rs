//! A deflate compressor for small packets.
//!
//! zlib is made for files. Before each stream it clears the table in which it looks for repeats,
//! 128 KB, and at the end it works out a code of the stream's own, to find for most small packets
//! that the code every reader knows is shorter. For a packet of 200 bytes that is nearly all of
//! its work. This one says them in as few bytes as zlib's level 4 and takes a half to a fifth of
//! the time:
//!
//! - Places count on from one packet to the next, so nothing is ever cleared: what the table
//!   holds of earlier packets lies further back than this one's beginning. (Where the count has
//!   come round it may not seem so. No harm: an entry is only a hint where to compare.)
//! - The last four places that began with the same four bytes stand side by side in one number,
//!   as in [`super::pack`], and what they have in common with this one is worked out without
//!   branches.
//! - Of a run of one byte only the beginning is noted. Packets are full of zeros, and otherwise
//!   the last four places alike would all be in the run just passed. Beginnings of runs lead to
//!   where the same number of zeros came before the same bytes.
//! - Whether a code of its own could be worth it is told from the counts, before one is made.

use super::pack::{AHEAD, Bits, Counts, SYMBOLS, Step, common, count, eight, hash, write_block};

/// Larger ones are left to zlib, which does better with them the larger they are.
pub const LARGEST: usize = 4096;

const FOUR: usize = 11;
type Four = [u64; 1 << FOUR];

/// A repeat of so many bytes is taken without a look at whether the next place has a longer one.
const ENOUGH: usize = 24;

/// The compressor, with its working memory.
pub struct Quick {
    /// The last four places that began with the same four bytes, 16 bits each, the newest lowest.
    four: Box<Four>,
    /// The place at which the next packet begins.
    next: u16,
    /// The input, and zeros behind it to look at without asking where it ends.
    input: Vec<u8>,
    steps: Vec<Step>,
}

impl Default for Quick {
    fn default() -> Self {
        Self { four: Box::new([0; 1 << FOUR]), next: 0, input: Vec::new(), steps: Vec::new() }
    }
}

/// The packet at hand.
struct Packet<'a> {
    b: &'a [u8],
    len: usize,
    start: u16,
}

impl Packet<'_> {
    #[inline(always)]
    fn place(&self, i: usize) -> u16 {
        self.start.wrapping_add(i as u16)
    }

    /// Notes place `i`, and says which began with the same bytes.
    #[inline(always)]
    fn note(&self, four: &mut Four, i: usize) -> u64 {
        let here = eight(self.b, i) as u32;
        let e = &mut four[hash::<FOUR>(here)];
        let were = *e;
        let in_run = i > 0 && eight(self.b, i - 1) as u32 == here;
        *e = if in_run { were } else { were << 16 | self.place(i) as u64 };
        were
    }

    /// Notes it, too, and says how long the longest repeat from there on is, and how far back.
    #[inline(always)]
    fn find(&self, four: &mut Four, i: usize) -> (usize, usize) {
        let b = self.b;
        let here = eight(b, i);
        let mut were = self.note(four, i);
        // The longest, as far as eight bytes tell, and of those the nearest.
        let mut best = 0;
        let mut far = [0; 4];
        let mut n_far = 0;
        for _ in 0..4 {
            let d = self.place(i).wrapping_sub(were as u16) as usize;
            were >>= 16;
            let within = d.wrapping_sub(1) < i;
            let differ = eight(b, if within { i - d } else { i }) ^ here;
            let l = if differ == 0 { 8 } else { differ.trailing_zeros() as usize / 8 };
            best = best.max(if within { l << 16 | (0xffff - d) } else { 0 });
            far[n_far & 3] = d;
            n_far += (within && l == 8) as usize;
        }
        let (mut long, mut from) = (best >> 16, 0xffff - (best & 0xffff));
        if long == 8 {
            for &d in &far[..n_far] {
                let l = common(b, i, i - d);
                if l > long {
                    (long, from) = (l, d);
                }
            }
        }
        (long.min(self.len - i), from)
    }
}

impl Quick {
    /// Appends deflate blocks that say `input` ([`LARGEST`] at most): a whole stream, or with
    /// `more` to come a part that ends on a whole byte.
    pub fn pack(&mut self, input: &[u8], more: bool, out: &mut Vec<u8>) {
        let n = input.len();
        assert!(n <= LARGEST);
        self.input.clear();
        self.input.extend_from_slice(input);
        self.input.resize(n + AHEAD, 0);
        let p = Packet { b: &self.input, len: n, start: self.next };
        self.next = p.place(n);
        let four = &mut *self.four;
        let steps = &mut self.steps;
        steps.clear();
        let mut h: Counts = [0; SYMBOLS];
        let mut step = |s: Step| {
            count(&mut h, s);
            steps.push(s);
        };

        // The repeat at the place at hand, if it was found from the one before.
        let mut found = None;
        let mut i = 0;
        while i < n {
            let (l, d) = found.take().unwrap_or_else(|| p.find(four, i));
            if l < 4 {
                step(input[i] as Step);
                i += 1;
                continue;
            }
            let mut noted = i + 1;
            if l < ENOUGH && noted < n {
                let next = p.find(four, noted);
                if next.0 > l {
                    step(input[i] as Step);
                    i += 1;
                    found = Some(next);
                    continue;
                }
                noted += 1;
            }
            step((l as Step) << 16 | d as Step);
            for j in noted..i + l {
                p.note(four, j);
            }
            i += l;
        }

        let mut w = Bits::new(out);
        write_block(&mut w, &mut h, steps, !more);
        match more {
            true => w.end_part(),
            false => w.align(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::pack::tests::{bytes, read};

    /// Whole streams and parts, of everything that can be in a packet, more than the places can
    /// be counted: all of it reads back.
    #[test]
    fn everything_reads_back() {
        let mut rng = fastrand::Rng::with_seed(11);
        let mut q = Quick::default();
        for round in 0..6000 {
            let some = |rng: &mut fastrand::Rng| {
                let len = [rng.usize(0..12), rng.usize(0..400), rng.usize(0..=LARGEST), LARGEST][[0, 1, 1, 1, 1, 2, 2, 3][round % 8]];
                bytes(rng, len)
            };
            let (a, b) = (some(&mut rng), some(&mut rng));
            let mut out = vec![1, 2, 3];
            q.pack(&a, true, &mut out);
            q.pack(&b, false, &mut out);
            assert!(read(&out[3..]) == [a, b].concat(), "round {round}");
        }
    }

    /// The point of it: what players are sent becomes about as small as with zlib. (This is a
    /// packet of a player's attributes, and the line that says who joined.)
    #[test]
    fn as_small_as_with_zlib() {
        let mut attributes = vec![0x87, 1, 1, 31, 0];
        for (n, v) in [1.0f64, 0.0, 0.0, 4.0, 10.0, 1.0, 4.5, 0.0, 1.0, 4.0, 0.0, 3.0, 1.0, 1.0, 0.08, 0.42, 0.0, 0.0, 20.0, 0.0, 1.0, 0.1, 0.0].iter().enumerate() {
            attributes.extend(v.to_be_bytes());
            attributes.extend([0, n as u8 + 1]);
        }
        let joined = b"}\n\x08\0\ttranslate\0\x19multiplayer.player.joined\t\0\x04with\n\0\0\0\x01\x08\0\x04text\0\x05Steve\n\0\x0bhover_event\x08\0\x06action\0\x0bshow_entity\x08\0\x02id\0\x10minecraft:player\x08\0\x04name\0\x05Steve\0\n\0\x0bclick_event\x08\0\x06action\0\x0fsuggest_command\x08\0\x07command\0\x0c/tell Steve \0\x08\0\tinsertion\0\x05Steve\0\0";
        let mut q = Quick::default();
        for packet in [&attributes[..], joined] {
            let (mut quick, mut zlib) = (Vec::new(), Vec::new());
            q.pack(packet, false, &mut quick);
            crate::net::deflate::Deflater::new(4).raw(packet, &mut zlib);
            assert!(read(&quick) == packet && quick.len() <= zlib.len() + 2, "{} bytes, zlib {}", quick.len(), zlib.len());
        }
    }
}
