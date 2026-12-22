//! Java Edition framing: `VarInt length | [VarInt data length] | (zlib) id + payload`.

use crate::net::buf::{Put, Reader, varint_len};
use crate::net::deflate::{SplicedTail, inflate, with_deflater, zlib_splice, zlib_splice_len};
use bytes::{Buf, BytesMut};
use std::io;

const MAX_FRAME: usize = 2 * 1024 * 1024;
const MAX_UNCOMPRESSED: usize = 8 * 1024 * 1024;

pub struct FrameReader {
    pub buf: BytesMut,
    compression: bool,
    scratch: Vec<u8>,
    cipher: Option<super::keys::Cfb8>,
}

impl FrameReader {
    pub fn new() -> Self {
        Self { buf: BytesMut::with_capacity(1024), compression: false, scratch: Vec::new(), cipher: None }
    }

    /// Decrypt everything from here on, including bytes already buffered.
    pub fn enable_encryption(&mut self, key: &[u8; 16], iv: &[u8; 16]) {
        self.cipher = Some(super::keys::Cfb8::new(key, iv));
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
        Self { buf, compression, scratch: Vec::new(), cipher: cipher.map(|(k, iv)| super::keys::Cfb8::new(&k, &iv)) }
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
        if len > MAX_FRAME {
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
    cipher: Option<super::keys::Cfb8>,
    threshold: Option<usize>,
    level: u32,
    body: Vec<u8>,
    tmp: Vec<u8>,
}

impl FrameWriter {
    pub fn new(level: u32) -> Self {
        Self { out: Vec::with_capacity(4 * 1024), cipher: None, threshold: None, level, body: Vec::with_capacity(256), tmp: Vec::new() }
    }

    pub fn enable_encryption(&mut self, key: &[u8; 16], iv: &[u8; 16]) {
        self.cipher = Some(super::keys::Cfb8::new(key, iv));
    }

    /// Continue a connection another process wrote up to here.
    pub fn resume(level: u32, threshold: Option<usize>, cipher: Option<([u8; 16], [u8; 16])>) -> Self {
        let mut w = Self::new(level);
        w.threshold = threshold;
        w.cipher = cipher.map(|(k, iv)| super::keys::Cfb8::new(&k, &iv));
        w
    }

    /// Encrypt the queued output in place (just before it is written).
    #[inline]
    pub fn seal(&mut self) {
        if let Some(c) = &mut self.cipher {
            c.encrypt(&mut self.out);
        }
    }

    /// Change the zlib level of the packets that follow.
    pub fn set_level(&mut self, level: u32) {
        self.level = level;
    }

    pub fn set_threshold(&mut self, t: usize) {
        self.threshold = Some(t);
    }

    /// Whether frames carry the data-length field (compression was switched on at login).
    pub fn compression(&self) -> bool {
        self.threshold.is_some()
    }

    /// Where the encryption stream is. Only meaningful with nothing left to write.
    pub fn cipher_state(&self) -> Option<([u8; 16], [u8; 16])> {
        self.cipher.as_ref().map(|c| c.state())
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
    pub fn frame(&mut self, body: &[u8]) {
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

    /// Frame a packet whose body is `head ++ tail`, where `tail` is shared and
    /// precompressed. No compression work happens here.
    pub fn frame_spliced(&mut self, head: &[u8], tail_raw: &[u8], tail: &SplicedTail) {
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

    /// Called after the buffer was written out: give back memory from bursts (joins).
    pub fn after_flush(&mut self) {
        self.out.clear();
        if self.out.capacity() > 64 * 1024 {
            self.out = Vec::with_capacity(4 * 1024);
        }
        if self.tmp.capacity() > 64 * 1024 {
            self.tmp = Vec::new();
        }
    }
}
