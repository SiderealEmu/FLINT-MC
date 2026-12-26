//! Byte buffer helpers shared by both protocols.
//!
//! Java Edition is big-endian with VarInts; Bedrock is mostly little-endian with
//! (zig-zag) VarInts. Both live here as small, inlined extension methods on `Vec<u8>`
//! and a zero-copy `Reader` over `&[u8]`.

use std::fmt;

#[derive(Debug)]
pub struct DecodeError(pub &'static str);

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for DecodeError {}
impl From<crate::nbt::NbtError> for DecodeError {
    fn from(e: crate::nbt::NbtError) -> DecodeError {
        DecodeError(e.0)
    }
}

pub type DResult<T> = Result<T, DecodeError>;

#[inline]
pub fn varint_len(v: u32) -> usize {
    match v {
        0..=0x7f => 1,
        0x80..=0x3fff => 2,
        0x4000..=0x1f_ffff => 3,
        0x20_0000..=0xfff_ffff => 4,
        _ => 5,
    }
}

pub trait Put {
    fn u8(&mut self, v: u8);
    fn bool(&mut self, v: bool);
    fn bytes(&mut self, v: &[u8]);
    fn uvar(&mut self, v: u32);
    fn uvar64(&mut self, v: u64);
    /// Java VarInt (two's complement in a u32).
    fn var(&mut self, v: i32) {
        self.uvar(v as u32)
    }
    /// Bedrock signed VarInt (zig-zag).
    fn zz32(&mut self, v: i32) {
        self.uvar(((v << 1) ^ (v >> 31)) as u32)
    }
    fn zz64(&mut self, v: i64) {
        self.uvar64(((v << 1) ^ (v >> 63)) as u64)
    }
    // Big-endian (Java)
    fn i16_be(&mut self, v: i16) {
        self.bytes(&v.to_be_bytes())
    }
    fn u16_be(&mut self, v: u16) {
        self.bytes(&v.to_be_bytes())
    }
    fn i32_be(&mut self, v: i32) {
        self.bytes(&v.to_be_bytes())
    }
    fn i64_be(&mut self, v: i64) {
        self.bytes(&v.to_be_bytes())
    }
    fn f32_be(&mut self, v: f32) {
        self.bytes(&v.to_be_bytes())
    }
    fn f64_be(&mut self, v: f64) {
        self.bytes(&v.to_be_bytes())
    }
    // Little-endian (Bedrock)
    fn i16_le(&mut self, v: i16) {
        self.bytes(&v.to_le_bytes())
    }
    fn u16_le(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes())
    }
    fn i32_le(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes())
    }
    fn u32_le(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes())
    }
    fn i64_le(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes())
    }
    fn u64_le(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes())
    }
    fn f32_le(&mut self, v: f32) {
        self.bytes(&v.to_le_bytes())
    }
    /// VarInt-length-prefixed UTF-8 string (both editions).
    fn str(&mut self, s: &str) {
        self.uvar(s.len() as u32);
        self.bytes(s.as_bytes());
    }
}

impl Put for Vec<u8> {
    #[inline]
    fn u8(&mut self, v: u8) {
        self.push(v)
    }
    #[inline]
    fn bool(&mut self, v: bool) {
        self.push(v as u8)
    }
    #[inline]
    fn bytes(&mut self, v: &[u8]) {
        self.extend_from_slice(v)
    }
    #[inline]
    fn uvar(&mut self, mut v: u32) {
        while v >= 0x80 {
            self.push((v as u8) | 0x80);
            v >>= 7;
        }
        self.push(v as u8);
    }
    #[inline]
    fn uvar64(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.push((v as u8) | 0x80);
            v >>= 7;
        }
        self.push(v as u8);
    }
}

/// Zero-copy cursor over a byte slice.
#[derive(Clone)]
pub struct Reader<'a> {
    pub buf: &'a [u8],
}

#[allow(dead_code)]
impl<'a> Reader<'a> {
    #[inline]
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf }
    }
    #[inline]
    pub fn remaining(&self) -> usize {
        self.buf.len()
    }
    #[inline]
    pub fn take(&mut self, n: usize) -> DResult<&'a [u8]> {
        if self.buf.len() < n {
            return Err(DecodeError("unexpected end of packet"));
        }
        let (a, b) = self.buf.split_at(n);
        self.buf = b;
        Ok(a)
    }
    #[inline]
    pub fn skip(&mut self, n: usize) -> DResult<()> {
        self.take(n).map(|_| ())
    }
    #[inline]
    pub fn peek_rest(&self) -> &'a [u8] {
        self.buf
    }
    pub fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.buf)
    }
    #[inline]
    pub fn u8(&mut self) -> DResult<u8> {
        Ok(self.take(1)?[0])
    }
    #[inline]
    pub fn bool(&mut self) -> DResult<bool> {
        Ok(self.u8()? != 0)
    }
    #[inline]
    fn arr<const N: usize>(&mut self) -> DResult<[u8; N]> {
        Ok(self.take(N)?.try_into().unwrap())
    }
    pub fn uvar(&mut self) -> DResult<u32> {
        let mut out = 0u32;
        for i in 0..5 {
            let b = self.u8()?;
            out |= ((b & 0x7f) as u32) << (7 * i);
            if b & 0x80 == 0 {
                return Ok(out);
            }
        }
        Err(DecodeError("varint too long"))
    }
    pub fn uvar64(&mut self) -> DResult<u64> {
        let mut out = 0u64;
        for i in 0..10 {
            let b = self.u8()?;
            out |= ((b & 0x7f) as u64) << (7 * i);
            if b & 0x80 == 0 {
                return Ok(out);
            }
        }
        Err(DecodeError("varlong too long"))
    }
    #[inline]
    pub fn var(&mut self) -> DResult<i32> {
        Ok(self.uvar()? as i32)
    }
    #[inline]
    pub fn zz32(&mut self) -> DResult<i32> {
        let v = self.uvar()?;
        Ok(((v >> 1) as i32) ^ -((v & 1) as i32))
    }
    #[inline]
    pub fn zz64(&mut self) -> DResult<i64> {
        let v = self.uvar64()?;
        Ok(((v >> 1) as i64) ^ -((v & 1) as i64))
    }
    pub fn i16_be(&mut self) -> DResult<i16> {
        Ok(i16::from_be_bytes(self.arr()?))
    }
    pub fn u16_be(&mut self) -> DResult<u16> {
        Ok(u16::from_be_bytes(self.arr()?))
    }
    pub fn i32_be(&mut self) -> DResult<i32> {
        Ok(i32::from_be_bytes(self.arr()?))
    }
    pub fn i64_be(&mut self) -> DResult<i64> {
        Ok(i64::from_be_bytes(self.arr()?))
    }
    pub fn f32_be(&mut self) -> DResult<f32> {
        Ok(f32::from_be_bytes(self.arr()?))
    }
    pub fn f64_be(&mut self) -> DResult<f64> {
        Ok(f64::from_be_bytes(self.arr()?))
    }
    pub fn u64_le(&mut self) -> DResult<u64> {
        Ok(u64::from_le_bytes(self.arr()?))
    }
    pub fn i16_le(&mut self) -> DResult<i16> {
        Ok(i16::from_le_bytes(self.arr()?))
    }
    pub fn u16_le(&mut self) -> DResult<u16> {
        Ok(u16::from_le_bytes(self.arr()?))
    }
    pub fn i32_le(&mut self) -> DResult<i32> {
        Ok(i32::from_le_bytes(self.arr()?))
    }
    pub fn u32_le(&mut self) -> DResult<u32> {
        Ok(u32::from_le_bytes(self.arr()?))
    }
    pub fn i64_le(&mut self) -> DResult<i64> {
        Ok(i64::from_le_bytes(self.arr()?))
    }
    pub fn f32_le(&mut self) -> DResult<f32> {
        Ok(f32::from_le_bytes(self.arr()?))
    }
    pub fn u24_le(&mut self) -> DResult<u32> {
        let b = self.take(3)?;
        Ok(b[0] as u32 | (b[1] as u32) << 8 | (b[2] as u32) << 16)
    }
    /// VarInt-prefixed UTF-8 string with a length cap.
    pub fn str(&mut self, max: usize) -> DResult<&'a str> {
        let n = self.uvar()? as usize;
        if n > max.saturating_mul(4) {
            return Err(DecodeError("string too long"));
        }
        std::str::from_utf8(self.take(n)?).map_err(|_| DecodeError("invalid utf-8"))
    }
}
