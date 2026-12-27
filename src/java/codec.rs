//! Java Edition framing: `VarInt length | [VarInt data length] | (zlib) id + payload`.

use crate::game::{Span, Wire};
use crate::net::buf::{Put, Reader, varint_len};
use crate::net::deflate::{SplicedTail, inflate, with_deflater, zlib_splice, zlib_splice_len};
use bytes::{Buf, BytesMut};
use std::io;

const MAX_FRAME: usize = 2 * 1024 * 1024;
/// The same for someone who has yet to say who they are: names and keys, nothing large.
const MAX_LOGIN_FRAME: usize = 32 * 1024;
const MAX_UNCOMPRESSED: usize = 8 * 1024 * 1024;

pub struct FrameReader {
    pub buf: BytesMut,
    compression: bool,
    scratch: Vec<u8>,
    cipher: Option<super::cfb8::Cfb8>,
    max_frame: usize,
}

impl FrameReader {
    pub fn new() -> Self {
        Self { buf: BytesMut::with_capacity(1024), compression: false, scratch: Vec::new(), cipher: None, max_frame: MAX_LOGIN_FRAME }
    }

    /// The player is known and may send packets of any size the game has.
    pub fn logged_in(&mut self) {
        self.max_frame = MAX_FRAME;
    }

    /// Decrypt everything from here on, including bytes already buffered.
    pub fn enable_encryption(&mut self, key: &[u8; 16], iv: &[u8; 16]) {
        self.cipher = Some(super::cfb8::Cfb8::new(key, iv));
        self.decrypt_from(0);
    }

    /// Decrypt bytes appended to `buf` at or after `start` (call after every read).
    #[inline]
    pub fn decrypt_from(&mut self, start: usize) {
        if let Some(c) = &mut self.cipher {
            c.decrypt(&mut self.buf[start..]);
        }
    }

    pub fn enable_compression(&mut self) {
        self.compression = true;
    }

    pub fn compression(&self) -> bool {
        self.compression
    }

    /// Where the decryption stream is (after everything buffered so far).
    pub fn cipher_state(&self) -> Option<([u8; 16], [u8; 16])> {
        self.cipher.as_ref().map(|c| c.state())
    }

    /// Continue a connection another process read up to here: `buffered` is what it had
    /// read (and decrypted) but not handled yet.
    pub fn resume(buffered: &[u8], compression: bool, cipher: Option<([u8; 16], [u8; 16])>) -> Self {
        let mut buf = BytesMut::with_capacity(buffered.len().max(1024));
        buf.extend_from_slice(buffered);
        Self { buf, compression, scratch: Vec::new(), cipher: cipher.map(|(k, iv)| super::cfb8::Cfb8::new(&k, &iv)), max_frame: MAX_FRAME }
    }

    /// Try to take one complete packet out of the buffer. Returns the packet bytes
    /// (id + payload) or `None` if more data is needed.
    pub fn next(&mut self) -> io::Result<Option<PacketBytes<'_>>> {
        let (len, hdr) = {
            let mut r = Reader::new(&self.buf[..]);
            match r.uvar() {
                Ok(l) => (l as usize, self.buf.len() - r.remaining()),
                Err(_) if self.buf.len() < 5 => return Ok(None),
                Err(_) => return Err(io::Error::new(io::ErrorKind::InvalidData, "bad frame length")),
            }
        };
        if len > self.max_frame {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
        }
        if self.buf.len() < hdr + len {
            self.buf.reserve(hdr + len - self.buf.len());
            return Ok(None);
        }
        self.buf.advance(hdr);
        let frame = self.buf.split_to(len);
        if !self.compression {
            return Ok(Some(PacketBytes::Owned(frame)));
        }
        let mut r = Reader::new(&frame[..]);
        let data_len = r.uvar().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.0))? as usize;
        let skip = frame.len() - r.remaining();
        if data_len == 0 {
            let mut frame = frame;
            frame.advance(skip);
            return Ok(Some(PacketBytes::Owned(frame)));
        }
        if data_len > MAX_UNCOMPRESSED {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "packet too large"));
        }
        self.scratch.clear();
        self.scratch.reserve(data_len);
        if !inflate(true, &frame[skip..], &mut self.scratch, data_len) || self.scratch.len() != data_len {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "bad compressed packet"));
        }
        Ok(Some(PacketBytes::Borrowed(&self.scratch)))
    }
}

pub enum PacketBytes<'a> {
    Owned(BytesMut),
    Borrowed(&'a [u8]),
}

impl PacketBytes<'_> {
    pub fn as_slice(&self) -> &[u8] {
        match self {
            PacketBytes::Owned(b) => b,
            PacketBytes::Borrowed(b) => b,
        }
    }
}

/// Outgoing frame buffer: packets are appended and flushed with a single write.
pub struct FrameWriter {
    pub out: Vec<u8>,
    cipher: Option<super::seal::Sealer>,
    threshold: Option<usize>,
    level: u32,
    body: Vec<u8>,
    tmp: Vec<u8>,
    /// The client is of an older version: what goes to it (and what comes) is turned.
    pub older: Option<Box<super::older::Older>>,
    /// The client takes its dimension for another one, and hears of the land in its terms.
    pub fit: Option<super::stay::Fit>,
}

impl FrameWriter {
    pub fn new(level: u32) -> Self {
        Self { out: Vec::with_capacity(4 * 1024), cipher: None, threshold: None, level, body: Vec::with_capacity(256), tmp: Vec::new(), older: None, fit: None }
    }

    pub fn enable_encryption(&mut self, key: &[u8; 16], iv: &[u8; 16]) {
        self.cipher = Some(super::seal::Sealer::new(super::cfb8::Cfb8::new(key, iv)));
    }

    /// Continue a connection another process wrote up to here.
    pub fn resume(level: u32, threshold: Option<usize>, cipher: Option<([u8; 16], [u8; 16])>) -> Self {
        let mut w = Self::new(level);
        w.threshold = threshold;
        w.cipher = cipher.map(|(k, iv)| super::seal::Sealer::new(super::cfb8::Cfb8::new(&k, &iv)));
        w
    }

    /// Encrypt the queued output in place (just before it is written).
    pub async fn seal(&mut self) {
        if let Some(c) = &mut self.cipher {
            c.seal(&mut self.out).await;
        }
    }

    /// Change the zlib level of the packets that follow.
    pub fn set_level(&mut self, level: u32) {
        self.level = level;
    }

    pub fn set_threshold(&mut self, t: usize) {
        self.threshold = Some(t);
    }

    pub fn threshold(&self) -> Option<usize> {
        self.threshold
    }

    /// Whether frames carry the data-length field (compression was switched on at login).
    pub fn compression(&self) -> bool {
        self.threshold.is_some()
    }

    /// Where the encryption stream is. Only meaningful with nothing left to write.
    pub fn cipher_state(&self) -> Option<([u8; 16], [u8; 16])> {
        self.cipher.as_ref().and_then(|c| c.state())
    }

    /// Start building a packet; write the payload into the returned buffer, then `finish`.
    #[inline]
    pub fn begin(&mut self, id: i32) -> &mut Vec<u8> {
        self.body.clear();
        self.body.var(id);
        &mut self.body
    }

    pub fn finish(&mut self) {
        let body = std::mem::take(&mut self.body);
        self.frame(&body);
        self.body = body;
    }

    /// Frame a complete packet body (id + payload).
    #[inline]
    pub fn frame(&mut self, body: &[u8]) {
        if let Some(fit) = self.fit
            && super::stay::Fit::turns(body)
        {
            return self.fitted(fit, body);
        }
        if self.older.is_some() {
            return self.turned(body);
        }
        self.put(body);
    }

    #[cold]
    fn fitted(&mut self, fit: super::stay::Fit, body: &[u8]) {
        match fit.turn(body) {
            Ok(b) => self.put(&b),
            Err(e) => log::warn!("a packet about land cannot be told in terms of another dimension: {e:?}"),
        }
    }

    /// The same for a client of an older version, which may get another packet, or several.
    #[cold]
    fn turned(&mut self, body: &[u8]) {
        let Some(mut o) = self.older.take() else { return };
        for b in o.outgoing(body) {
            self.put(&b);
        }
        self.older = Some(o);
    }

    fn put(&mut self, body: &[u8]) {
        match self.threshold {
            None => {
                self.out.uvar(body.len() as u32);
                self.out.extend_from_slice(body);
            }
            Some(t) if body.len() < t => {
                self.out.uvar(body.len() as u32 + 1);
                self.out.push(0);
                self.out.extend_from_slice(body);
            }
            Some(_) => {
                self.tmp.clear();
                let tmp = &mut self.tmp;
                with_deflater(self.level, |d| d.zlib(body, tmp));
                let data_len = body.len() as u32;
                self.out.uvar((varint_len(data_len) + self.tmp.len()) as u32);
                self.out.uvar(data_len);
                self.out.extend_from_slice(&self.tmp);
            }
        }
    }

    /// Whether packets framed for others may be copied to `out` (given the same threshold).
    pub fn takes_shared(&self) -> bool {
        self.older.is_none() && self.level != 0
    }

    /// Make room for what is about to be framed, all at once.
    pub fn reserve(&mut self, n: usize) {
        self.out.reserve(n);
    }

    /// Frame a packet whose body is `head ++ tail`, where `tail` is shared and
    /// precompressed. No compression work happens here.
    pub fn frame_spliced(&mut self, head: &[u8], tail_raw: &[u8], tail: &SplicedTail) {
        if self.older.is_some() || self.fit.is_some() {
            let mut body = head.to_vec();
            if tail_raw.len() == tail.len {
                body.extend_from_slice(tail_raw);
            } else if !tail.unpack(&mut body) {
                log::warn!("a shared packet could not be unpacked to be told in another way");
                return;
            }
            return self.frame(&body);
        }
        let total = head.len() + tail.len;
        debug_assert!(tail_raw.len() == tail.len || total >= self.threshold.unwrap_or(usize::MAX));
        match self.threshold {
            None => {
                self.out.uvar(total as u32);
                self.out.extend_from_slice(head);
                self.out.extend_from_slice(tail_raw);
            }
            Some(t) if total < t => {
                self.out.uvar(total as u32 + 1);
                self.out.push(0);
                self.out.extend_from_slice(head);
                self.out.extend_from_slice(tail_raw);
            }
            Some(_) => {
                let zlen = zlib_splice_len(head.len(), tail);
                self.out.uvar((varint_len(total as u32) + zlen) as u32);
                self.out.uvar(total as u32);
                zlib_splice(head, tail, &mut self.out);
            }
        }
    }

    /// Packet `i` of `wire`. Neighbours are copied together: `run` is the stretch still to
    /// be copied, and `end_shared` has to follow the last one (and come before any other
    /// packet).
    #[inline]
    pub fn shared(&mut self, wire: &Wire, i: usize, run: &mut std::ops::Range<usize>) {
        let Span { frame, body, end } = wire.spans[i];
        if body == end {
            return;
        }
        if frame == body || wire.threshold != self.threshold || self.older.is_some() {
            self.end_shared(wire, run);
            self.frame(&wire.bytes[body as usize..end as usize]);
        } else if run.end == frame as usize {
            run.end = end as usize;
        } else {
            self.end_shared(wire, run);
            *run = frame as usize..end as usize;
        }
    }

    #[inline]
    pub fn end_shared(&mut self, wire: &Wire, run: &mut std::ops::Range<usize>) {
        self.out.extend_from_slice(&wire.bytes[std::mem::take(run)]);
    }

    /// Called after the buffer was written out: give back memory from bursts (joins).
    pub fn after_flush(&mut self) {
        self.out.clear();
        if self.out.capacity() > 64 * 1024 {
            self.out = Vec::with_capacity(4 * 1024);
        }
        // (These two are only as large as the largest packet: most are a few hundred bytes, and one with
        // the biomes of many chunks is 150 KB.)
        if self.tmp.capacity() > 16 * 1024 {
            self.tmp = Vec::new();
        }
        if self.body.capacity() > 16 * 1024 {
            self.body = Vec::with_capacity(256);
        }
    }
}

#[cfg(test)]
mod shared_tests {
    use super::*;

    /// A connection that sent one large packet does not keep the room for it.
    #[test]
    fn large_packets_leave_no_room_behind() {
        for threshold in [None, Some(256)] {
            let mut w = FrameWriter::new(6);
            w.threshold = threshold;
            for n in [10, 300_000, 10] {
                let mut rng = fastrand::Rng::with_seed(n as u64);
                w.begin(5).extend((0..n).map(|_| rng.u8(..)));
                w.finish();
                assert!(w.out.len() > n);
                w.after_flush();
                assert!(w.out.is_empty() && w.out.capacity() + w.body.capacity() + w.tmp.capacity() < 100_000, "{n}");
            }
        }
    }

    /// Copying stretches of shared packets writes what framing each one by itself writes,
    /// whatever a client skips and whichever thresholds the two have.
    #[test]
    fn only_players_send_large_packets() {
        let read = |logged_in: bool, len: usize| {
            let mut rd = FrameReader::new();
            if logged_in {
                rd.logged_in();
            }
            rd.buf.extend_from_slice(&{
                let mut head = Vec::new();
                head.uvar(len as u32);
                head
            });
            rd.next().map(|p| p.is_some()).is_ok()
        };
        assert!(read(false, 20_000) && !read(false, 100_000));
        assert!(read(true, 100_000) && !read(true, 3 << 20));
    }

    #[test]
    fn shared_packets_are_the_same_bytes() {
        let mut rng = fastrand::Rng::with_seed(11);
        for round in 0..400 {
            let made_for = [None, Some(0), Some(64), Some(256)][rng.usize(..4)];
            let own = if round % 4 == 0 { [None, Some(64), Some(256)][rng.usize(..3)] } else { made_for };
            let bodies: Vec<Vec<u8>> = (0..rng.usize(..40))
                .map(|_| {
                    let len = [0, 1, 11, 63, 64, 126, 127, 128, 255, 256, 700][rng.usize(..11)];
                    (0..len).map(|_| rng.u8(..5)).collect()
                })
                .collect();
            let mut wire = Wire::new(made_for, bodies.len(), 18);
            bodies.iter().for_each(|b| wire.add(|out| out.extend_from_slice(b)));
            let (mut a, mut b) = (FrameWriter::new(6), FrameWriter::new(6));
            (a.threshold, b.threshold) = (own, own);
            let mut run = 0..0;
            for (i, body) in bodies.iter().enumerate() {
                if rng.u8(..4) == 0 {
                    continue;
                }
                a.shared(&wire, i, &mut run);
                if !body.is_empty() {
                    b.frame(body);
                }
            }
            a.end_shared(&wire, &mut run);
            assert_eq!(a.out, b.out, "threshold {own:?}, packets made for {made_for:?}");
        }
    }
}
