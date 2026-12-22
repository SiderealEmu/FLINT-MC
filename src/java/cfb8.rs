//! AES-128 in CFB-8 mode, the Java Edition stream cipher (one per direction).
//!
//! CFB-8 runs a whole AES block for every byte, and each byte of an encrypted stream needs
//! the one before it: a processor's AES unit, which could have a dozen blocks on the way at
//! once, does one after the other. Different players' streams have nothing to do with each
//! other though, so [`encrypt_all`] takes several along side by side, a byte of each at a
//! time, at little more than the cost of one (`super::seal` brings them together).
//! Decrypting has all its input from the start and runs side by side with itself.
//!
//! `tools/bench` compiles this file too, for its bots.

use aes::Aes128;
use aes::cipher::{BlockEncrypt, KeyInit, generic_array::GenericArray};

/// How many blocks go through the AES unit side by side.
pub const LANES: usize = 8;

#[derive(Clone)]
#[repr(C, align(16))]
pub struct Cfb8 {
    /// The key for every round; the first one is the key itself.
    rounds: [[u8; 16]; 11],
    /// The last 16 bytes of the encrypted stream.
    last: [u8; 16],
}

const SBOX: [u8; 256] = sbox();

/// The AES substitution box: inverses in GF(2^8), then an affine map.
const fn sbox() -> [u8; 256] {
    let mut s = [0; 256];
    let (mut p, mut q) = (1u8, 1u8);
    loop {
        // p times 3, q divided by 3: q is always p's inverse.
        p = p ^ (p << 1) ^ if p & 0x80 != 0 { 0x1b } else { 0 };
        q ^= q << 1;
        q ^= q << 2;
        q ^= q << 4;
        if q & 0x80 != 0 {
            q ^= 0x09;
        }
        s[p as usize] = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4) ^ 0x63;
        if p == 1 {
            break;
        }
    }
    s[0] = 0x63;
    s
}

fn expand(key: &[u8; 16]) -> [[u8; 16]; 11] {
    let mut r = [*key; 11];
    let mut rcon = 1u8;
    for n in 1..11 {
        let p = r[n - 1];
        let mut t = [SBOX[p[13] as usize] ^ rcon, SBOX[p[14] as usize], SBOX[p[15] as usize], SBOX[p[12] as usize]];
        for i in 0..16 {
            t[i % 4] ^= p[i];
            r[n][i] = t[i % 4];
        }
        rcon = (rcon << 1) ^ if rcon & 0x80 != 0 { 0x1b } else { 0 };
    }
    r
}

impl Cfb8 {
    pub fn new(key: &[u8; 16], iv: &[u8; 16]) -> Self {
        Self { rounds: expand(key), last: *iv }
    }

    /// The key and where the stream is now: `new` with these continues it (a live update
    /// hands the connection to the next server process).
    pub fn state(&self) -> ([u8; 16], [u8; 16]) {
        (self.rounds[0], self.last)
    }

    pub fn encrypt(&mut self, data: &mut [u8]) {
        if hw::there() {
            // SAFETY: the instructions are there, and the stream and the bytes are ours.
            unsafe { hw::encrypt(&mut [(self, data.as_mut_ptr())], data.len()) }
        } else {
            self.soft(data, true);
        }
    }

    pub fn decrypt(&mut self, data: &mut [u8]) {
        if hw::there() {
            // SAFETY: the instructions are there.
            unsafe { hw::decrypt(self, data) }
        } else {
            self.soft(data, false);
        }
    }

    /// For processors without AES instructions.
    fn soft(&mut self, data: &mut [u8], encrypt: bool) {
        let aes = Aes128::new(GenericArray::from_slice(&self.rounds[0]));
        for x in data {
            let mut b = GenericArray::from(self.last);
            aes.encrypt_block(&mut b);
            let out = *x ^ b[0];
            self.last.copy_within(1.., 0);
            self.last[15] = if encrypt { out } else { *x };
            *x = out;
        }
    }
}

/// Bytes to encrypt, and the stream they are the next part of.
pub struct Load {
    pub cipher: Box<Cfb8>,
    pub data: Vec<u8>,
}

/// Encrypt every load `next` has, [`LANES`] at a time side by side, and hand each to `done`
/// as soon as it is through.
pub fn encrypt_all<T>(mut next: impl FnMut() -> Option<(T, Load)>, mut done: impl FnMut(T, Load)) {
    if !hw::there() {
        while let Some((t, mut l)) = next() {
            l.cipher.encrypt(&mut l.data);
            done(t, l);
        }
        return;
    }
    // The loads under way, with how far each one is.
    let mut lanes: Vec<(T, Load, usize)> = Vec::with_capacity(LANES);
    loop {
        while lanes.len() < LANES
            && let Some((t, l)) = next()
        {
            lanes.push((t, l, 0));
        }
        let Some(len) = lanes.iter().map(|(_, l, at)| l.data.len() - at).min() else { return };
        let mut at = lanes.iter_mut().map(|(_, l, at)| (&raw mut *l.cipher, l.data[*at..].as_mut_ptr()));
        // SAFETY: the instructions are there, and every load is its own and has `len` bytes left.
        unsafe {
            match at.len() {
                1 => hw::encrypt::<1>(&mut take(&mut at), len),
                2 => hw::encrypt::<2>(&mut take(&mut at), len),
                3 => hw::encrypt::<3>(&mut take(&mut at), len),
                4 => hw::encrypt::<4>(&mut take(&mut at), len),
                5 => hw::encrypt::<5>(&mut take(&mut at), len),
                6 => hw::encrypt::<6>(&mut take(&mut at), len),
                7 => hw::encrypt::<7>(&mut take(&mut at), len),
                _ => hw::encrypt::<LANES>(&mut take(&mut at), len),
            }
        }
        lanes.iter_mut().for_each(|(_, _, at)| *at += len);
        for (t, l, _) in lanes.extract_if(.., |(_, l, at)| *at == l.data.len()) {
            done(t, l);
        }
    }
}

type Lane = (*mut Cfb8, *mut u8);

fn take<const N: usize>(lanes: &mut impl Iterator<Item = Lane>) -> [Lane; N] {
    std::array::from_fn(|_| lanes.next().expect("as many as counted"))
}

/// The AES instructions of x86-64 and 64 bit ARM, which take the same shape.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
mod hw {
    use super::*;

    #[cfg(target_arch = "x86_64")]
    mod isa {
        pub use std::arch::x86_64::*;
        pub type V = __m128i;
        pub fn there() -> bool {
            is_x86_feature_detected!("aes") && is_x86_feature_detected!("ssse3")
        }
    }
    #[cfg(target_arch = "aarch64")]
    mod isa {
        pub use std::arch::aarch64::*;
        pub type V = uint8x16_t;
        pub fn there() -> bool {
            std::arch::is_aarch64_feature_detected!("aes")
        }
    }
    pub use isa::there;
    use isa::*;

    #[inline(always)]
    unsafe fn load(b: *const u8) -> V {
        #[cfg(target_arch = "x86_64")]
        return unsafe { _mm_loadu_si128(b.cast()) };
        #[cfg(target_arch = "aarch64")]
        return unsafe { vld1q_u8(b) };
    }
    #[inline(always)]
    unsafe fn store(b: *mut u8, v: V) {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            _mm_storeu_si128(b.cast(), v)
        };
        #[cfg(target_arch = "aarch64")]
        unsafe {
            vst1q_u8(b, v)
        };
    }
    /// A block with `b` in front, for `xor` and `push`.
    #[inline]
    #[cfg_attr(target_arch = "x86_64", target_feature(enable = "aes,ssse3"))]
    #[cfg_attr(target_arch = "aarch64", target_feature(enable = "neon,aes"))]
    fn byte(b: u8) -> V {
        #[cfg(target_arch = "x86_64")]
        return _mm_cvtsi32_si128(b as i32);
        #[cfg(target_arch = "aarch64")]
        return vsetq_lane_u8::<0>(b, vdupq_n_u8(0));
    }
    #[inline]
    #[cfg_attr(target_arch = "x86_64", target_feature(enable = "aes,ssse3"))]
    #[cfg_attr(target_arch = "aarch64", target_feature(enable = "neon,aes"))]
    fn first(v: V) -> u8 {
        #[cfg(target_arch = "x86_64")]
        return _mm_cvtsi128_si32(v) as u8;
        #[cfg(target_arch = "aarch64")]
        return vgetq_lane_u8::<0>(v);
    }
    #[inline]
    #[cfg_attr(target_arch = "x86_64", target_feature(enable = "aes,ssse3"))]
    #[cfg_attr(target_arch = "aarch64", target_feature(enable = "neon,aes"))]
    fn xor(a: V, b: V) -> V {
        #[cfg(target_arch = "x86_64")]
        return _mm_xor_si128(a, b);
        #[cfg(target_arch = "aarch64")]
        return veorq_u8(a, b);
    }
    /// `last` moved on by the first byte of `c`.
    #[inline]
    #[cfg_attr(target_arch = "x86_64", target_feature(enable = "aes,ssse3"))]
    #[cfg_attr(target_arch = "aarch64", target_feature(enable = "neon,aes"))]
    fn push(last: V, c: V) -> V {
        #[cfg(target_arch = "x86_64")]
        return _mm_alignr_epi8::<1>(c, last);
        #[cfg(target_arch = "aarch64")]
        return vextq_u8::<1>(last, c);
    }

    /// AES of every lane's block with its own keys.
    #[inline]
    #[cfg_attr(target_arch = "x86_64", target_feature(enable = "aes,ssse3"))]
    #[cfg_attr(target_arch = "aarch64", target_feature(enable = "neon,aes"))]
    unsafe fn aes<const N: usize>(mut b: [V; N], keys: &[*const [[u8; 16]; 11]; N]) -> [V; N] {
        let k = |lane: usize, round: usize| unsafe { load((*keys[lane])[round].as_ptr()) };
        #[cfg(target_arch = "x86_64")]
        {
            for i in 0..N {
                b[i] = _mm_xor_si128(b[i], k(i, 0));
            }
            for r in 1..10 {
                for i in 0..N {
                    b[i] = _mm_aesenc_si128(b[i], k(i, r));
                }
            }
            for i in 0..N {
                b[i] = _mm_aesenclast_si128(b[i], k(i, 10));
            }
        }
        #[cfg(target_arch = "aarch64")]
        {
            for r in 0..9 {
                for i in 0..N {
                    b[i] = vaesmcq_u8(vaeseq_u8(b[i], k(i, r)));
                }
            }
            for i in 0..N {
                b[i] = veorq_u8(vaeseq_u8(b[i], k(i, 9)), k(i, 10));
            }
        }
        b
    }

    /// The next `len` bytes of `N` streams, a byte of each at a time.
    #[cfg_attr(target_arch = "x86_64", target_feature(enable = "aes,ssse3"))]
    #[cfg_attr(target_arch = "aarch64", target_feature(enable = "neon,aes"))]
    pub unsafe fn encrypt<const N: usize>(lanes: &mut [Lane; N], len: usize) {
        unsafe {
            let keys = lanes.map(|(c, _)| &raw const (*c).rounds);
            let mut last = lanes.map(|(c, _)| load((*c).last.as_ptr()));
            for at in 0..len {
                let out = aes(last, &keys);
                for i in 0..N {
                    let p = lanes[i].1.add(at);
                    let c = xor(out[i], byte(*p));
                    *p = first(c);
                    last[i] = push(last[i], c);
                }
            }
            for i in 0..N {
                store((*lanes[i].0).last.as_mut_ptr(), last[i]);
            }
        }
    }

    #[cfg_attr(target_arch = "x86_64", target_feature(enable = "aes,ssse3"))]
    #[cfg_attr(target_arch = "aarch64", target_feature(enable = "neon,aes"))]
    pub unsafe fn decrypt(c: &mut Cfb8, data: &mut [u8]) {
        for part in data.chunks_mut(64) {
            // The stream so far and what comes now, in one piece.
            let mut seen = [0u8; 16 + 64];
            seen[..16].copy_from_slice(&c.last);
            seen[16..16 + part.len()].copy_from_slice(part);
            let keys = [&raw const c.rounds; LANES];
            for (g, group) in part.chunks_mut(LANES).enumerate() {
                // SAFETY: the blocks start at most 63 bytes in, 16 before the end.
                let out = unsafe { aes(std::array::from_fn::<V, LANES, _>(|i| load(seen.as_ptr().add(g * LANES + i))), &keys) };
                for (x, o) in group.iter_mut().zip(out) {
                    *x ^= first(o);
                }
            }
            c.last.copy_from_slice(&seen[part.len()..part.len() + 16]);
        }
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
mod hw {
    use super::*;
    pub fn there() -> bool {
        false
    }
    pub unsafe fn encrypt<const N: usize>(_: &mut [Lane; N], _: usize) {}
    pub unsafe fn decrypt(_: &mut Cfb8, _: &mut [u8]) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key schedule and block of FIPS-197, appendix A.1.
    #[test]
    fn key_schedule_known_answer() {
        let key = 0x2b7e151628aed2a6abf7158809cf4f3cu128.to_be_bytes();
        let r = expand(&key);
        assert_eq!(u128::from_be_bytes(r[1]), 0xa0fafe1788542cb123a339392a6c7605);
        assert_eq!(u128::from_be_bytes(r[10]), 0xd014f9a8c9ee2589e13f0cc8b6630ca6);
    }

    /// Every way to run a stream gives what the plain one does, in pieces of any size, and
    /// leaves the stream at the same place.
    #[test]
    fn side_by_side_is_the_same_stream() {
        let mut r = fastrand::Rng::with_seed(17);
        for round in 0..400 {
            let n = r.usize(..40);
            let mut plain: Vec<Cfb8> = (0..n).map(|_| Cfb8::new(&std::array::from_fn(|_| r.u8(..)), &std::array::from_fn(|_| r.u8(..)))).collect();
            let (mut one, mut many, mut back) = (plain.clone(), plain.clone(), plain.clone());
            for _ in 0..3 {
                let text: Vec<Vec<u8>> = (0..n).map(|_| (0..[0, 1, 7, 15, 16, 17, 63, 64, 65, 300, 1500][r.usize(..11)]).map(|_| r.u8(..)).collect()).collect();
                let (mut a, mut b, mut c) = (text.clone(), text.clone(), text.clone());
                plain.iter_mut().zip(&mut a).for_each(|(s, d)| s.soft(d, true));
                one.iter_mut().zip(&mut b).for_each(|(s, d)| s.encrypt(d));
                let mut loads = many.iter().zip(&c).enumerate().map(|(i, (s, d))| (i, Load { cipher: Box::new(s.clone()), data: d.clone() })).collect::<Vec<_>>().into_iter();
                encrypt_all(|| loads.next(), |i, l| (many[i], c[i]) = (*l.cipher, l.data));
                assert!(a == b && a == c, "round {round}, {n} streams");
                if round % 2 == 0 {
                    back.iter_mut().zip(&mut c).for_each(|(s, d)| s.decrypt(d));
                } else {
                    back.iter_mut().zip(&mut c).for_each(|(s, d)| s.soft(d, false));
                }
                assert!(c == text);
                for i in 0..n {
                    assert!([&one, &many, &back].iter().all(|s| s[i].state() == plain[i].state()));
                }
            }
        }
    }
}
