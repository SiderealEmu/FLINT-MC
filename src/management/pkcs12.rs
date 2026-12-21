//! Just enough PKCS #12 (RFC 7292) to read the certificate chain and private key out of a
//! keystore made by Java's keytool or OpenSSL 3: bags encrypted with PBES2 (PBKDF2 and
//! AES-CBC), the usual choice of both since 2019, and the password MAC checked with the
//! PKCS #12 key derivation. Older keystores (3DES, RC2) are refused with a message.

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};

const DATA: &str = "1.2.840.113549.1.7.1";
const ENCRYPTED_DATA: &str = "1.2.840.113549.1.7.6";
const KEY_BAG: &str = "1.2.840.113549.1.12.10.1.1";
const SHROUDED_KEY_BAG: &str = "1.2.840.113549.1.12.10.1.2";
const CERT_BAG: &str = "1.2.840.113549.1.12.10.1.3";
const X509_CERT: &str = "1.2.840.113549.1.9.22.1";
const LOCAL_KEY_ID: &str = "1.2.840.113549.1.9.21";
const PBES2: &str = "1.2.840.113549.1.5.13";
const PBKDF2: &str = "1.2.840.113549.1.5.12";

type Result<T> = std::result::Result<T, String>;

/// The certificates (the key's own first) and the private key.
pub fn read(der: &[u8], password: &str) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
    let bad = || "Keystore is not a valid PKCS12 file".to_string();
    let pfx = Der::new(der).one(0x30).ok_or_else(bad)?;
    let mut pfx = Der::new(pfx);
    pfx.one(0x02).ok_or_else(bad)?;
    let auth_safe = pfx.one(0x30).ok_or_else(bad)?;
    let (kind, content) = content_info(auth_safe).ok_or_else(bad)?;
    if kind != DATA {
        return Err("Keystore uses public-key integrity, which is not supported".into());
    }
    let safes = Der::new(content).one(0x04).ok_or_else(bad)?;
    if let Some(mac) = pfx.one(0x30) {
        check_mac(mac, safes, password)?;
    }
    let mut keys: Vec<(Vec<u8>, Option<Vec<u8>>)> = Vec::new();
    let mut certs: Vec<(Vec<u8>, Option<Vec<u8>>)> = Vec::new();
    let mut list = Der::new(Der::new(safes).one(0x30).ok_or_else(bad)?);
    while let Some(ci) = list.one(0x30) {
        let (kind, content) = content_info(ci).ok_or_else(bad)?;
        let bags = match kind.as_str() {
            DATA => Der::new(content).one(0x04).ok_or_else(bad)?.to_vec(),
            ENCRYPTED_DATA => {
                let mut ed = Der::new(Der::new(content).one(0x30).ok_or_else(bad)?);
                ed.one(0x02).ok_or_else(bad)?;
                let mut eci = Der::new(ed.one(0x30).ok_or_else(bad)?);
                eci.oid().ok_or_else(bad)?;
                let alg = eci.one(0x30).ok_or_else(bad)?;
                let data = match eci.next() {
                    Some((0x80, d)) => d.to_vec(),
                    Some((0xa0, d)) => {
                        let mut parts = Der::new(d);
                        let mut out = Vec::new();
                        while let Some(p) = parts.one(0x04) {
                            out.extend_from_slice(p);
                        }
                        out
                    }
                    _ => return Err(bad()),
                };
                decrypt(alg, &data, password)?
            }
            _ => continue,
        };
        let mut bags = Der::new(Der::new(&bags).one(0x30).ok_or_else(bad)?);
        while let Some(bag) = bags.one(0x30) {
            let mut bag = Der::new(bag);
            let id = bag.oid().ok_or_else(bad)?;
            let value = Der::new(bag.one(0xa0).ok_or_else(bad)?).one(0x30).ok_or_else(bad)?;
            let key_id = bag.one(0x31).and_then(local_key_id);
            match id.as_str() {
                KEY_BAG => keys.push((value.to_vec(), key_id)),
                SHROUDED_KEY_BAG => {
                    let mut epki = Der::new(value);
                    let alg = epki.one(0x30).ok_or_else(bad)?;
                    let data = epki.one(0x04).ok_or_else(bad)?;
                    keys.push((decrypt(alg, data, password)?, key_id));
                }
                CERT_BAG => {
                    let mut cb = Der::new(value);
                    if cb.oid().as_deref() == Some(X509_CERT) {
                        let cert = Der::new(cb.one(0xa0).ok_or_else(bad)?).one(0x04).ok_or_else(bad)?;
                        certs.push((cert.to_vec(), key_id));
                    }
                }
                _ => {}
            }
        }
    }
    let Some((key, key_id)) = keys.into_iter().next() else { return Err("Keystore holds no private key".into()) };
    if certs.is_empty() {
        return Err("Keystore holds no certificate".into());
    }
    if let Some(i) = certs.iter().position(|c| c.1.is_some() && c.1 == key_id) {
        let own = certs.remove(i);
        certs.insert(0, own);
    }
    Ok((certs.into_iter().map(|c| CertificateDer::from(c.0)).collect(), PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(with_public_key(key)))))
}

/// An EC key written again with its public key: Java leaves that optional field out, and
/// rustls (ring) wants it.
fn with_public_key(key: Vec<u8>) -> Vec<u8> {
    use p256::pkcs8::{DecodePrivateKey, EncodePrivateKey};
    let curve = (|| {
        let mut info = Der::new(Der::new(&key).one(0x30)?);
        info.one(0x02)?;
        let mut alg = Der::new(info.one(0x30)?);
        (alg.oid()? == "1.2.840.10045.2.1").then_some(())?;
        alg.oid()
    })();
    let again = match curve.as_deref() {
        Some("1.2.840.10045.3.1.7") => p256::SecretKey::from_pkcs8_der(&key).ok().and_then(|k| k.to_pkcs8_der().ok()),
        Some("1.3.132.0.34") => p384::SecretKey::from_pkcs8_der(&key).ok().and_then(|k| k.to_pkcs8_der().ok()),
        _ => None,
    };
    again.map_or(key, |d| d.as_bytes().to_vec())
}

fn content_info(der: &[u8]) -> Option<(String, &[u8])> {
    let mut ci = Der::new(der);
    let kind = ci.oid()?;
    Some((kind, ci.one(0xa0)?))
}

fn local_key_id(attrs: &[u8]) -> Option<Vec<u8>> {
    let mut attrs = Der::new(attrs);
    while let Some(a) = attrs.one(0x30) {
        let mut a = Der::new(a);
        if a.oid().as_deref() == Some(LOCAL_KEY_ID) {
            return Some(Der::new(a.one(0x31)?).one(0x04)?.to_vec());
        }
    }
    None
}

/// PBES2 (RFC 8018) with PBKDF2 and AES-CBC.
fn decrypt(alg: &[u8], data: &[u8], password: &str) -> Result<Vec<u8>> {
    let bad = || "Keystore encryption parameters are not valid".to_string();
    let mut alg = Der::new(alg);
    let oid = alg.oid().ok_or_else(bad)?;
    if oid != PBES2 {
        return Err(format!("Keystore encryption {oid} is not supported: make the keystore with PBES2 and AES (the default of keytool and OpenSSL 3)"));
    }
    let mut params = Der::new(alg.one(0x30).ok_or_else(bad)?);
    let mut kdf = Der::new(params.one(0x30).ok_or_else(bad)?);
    if kdf.oid().as_deref() != Some(PBKDF2) {
        return Err("Keystore key derivation is not supported".into());
    }
    let mut kp = Der::new(kdf.one(0x30).ok_or_else(bad)?);
    let salt = kp.one(0x04).ok_or_else(bad)?;
    let iterations = int(kp.one(0x02).ok_or_else(bad)?).ok_or_else(bad)?;
    let mut prf = ring::pbkdf2::PBKDF2_HMAC_SHA1;
    let mut key_len = None;
    while let Some((tag, v)) = kp.next() {
        match tag {
            0x02 => key_len = int(v),
            0x30 => {
                prf = match Der::new(v).oid().as_deref() {
                    Some("1.2.840.113549.2.7") => ring::pbkdf2::PBKDF2_HMAC_SHA1,
                    Some("1.2.840.113549.2.9") => ring::pbkdf2::PBKDF2_HMAC_SHA256,
                    Some("1.2.840.113549.2.10") => ring::pbkdf2::PBKDF2_HMAC_SHA384,
                    Some("1.2.840.113549.2.11") => ring::pbkdf2::PBKDF2_HMAC_SHA512,
                    _ => return Err("Keystore key derivation hash is not supported".into()),
                }
            }
            _ => return Err(bad()),
        }
    }
    let mut enc = Der::new(params.one(0x30).ok_or_else(bad)?);
    let cipher = enc.oid().ok_or_else(bad)?;
    let iv = enc.one(0x04).ok_or_else(bad)?;
    let size = match cipher.as_str() {
        "2.16.840.1.101.3.4.1.2" => 16,
        "2.16.840.1.101.3.4.1.22" => 24,
        "2.16.840.1.101.3.4.1.42" => 32,
        _ => return Err(format!("Keystore cipher {cipher} is not supported")),
    };
    if key_len.is_some_and(|l| l != size as u32) || iv.len() != 16 || iterations == 0 || data.is_empty() || data.len() % 16 != 0 {
        return Err(bad());
    }
    let mut key = vec![0u8; size];
    ring::pbkdf2::derive(prf, std::num::NonZeroU32::new(iterations).ok_or_else(bad)?, salt, password.as_bytes(), &mut key);
    let wrong = || "Keystore password was incorrect".to_string();
    let mut out = cbc_decrypt(&key, iv, data);
    let pad = *out.last().ok_or_else(wrong)? as usize;
    if pad == 0 || pad > 16 || out[out.len() - pad..].iter().any(|b| *b as usize != pad) {
        return Err(wrong());
    }
    out.truncate(out.len() - pad);
    Ok(out)
}

fn cbc_decrypt(key: &[u8], iv: &[u8], data: &[u8]) -> Vec<u8> {
    use aes::cipher::{BlockDecrypt, KeyInit, generic_array::GenericArray};
    fn run<C: BlockDecrypt + KeyInit>(key: &[u8], iv: &[u8], data: &[u8]) -> Vec<u8> {
        let c = C::new_from_slice(key).expect("key size checked");
        let mut prev: [u8; 16] = iv.try_into().expect("iv size checked");
        let mut out = Vec::with_capacity(data.len());
        for block in data.chunks_exact(16) {
            let mut b = GenericArray::clone_from_slice(block);
            c.decrypt_block(&mut b);
            out.extend(b.iter().zip(prev.iter()).map(|(x, p)| x ^ p));
            prev.copy_from_slice(block);
        }
        out
    }
    match key.len() {
        16 => run::<aes::Aes128>(key, iv, data),
        24 => run::<aes::Aes192>(key, iv, data),
        _ => run::<aes::Aes256>(key, iv, data),
    }
}

/// The keystore's integrity MAC: HMAC over the contents with a key from the PKCS #12 key
/// derivation (appendix B), which is how a wrong password is told apart.
fn check_mac(mac_data: &[u8], content: &[u8], password: &str) -> Result<()> {
    let bad = || "Keystore MAC is not valid".to_string();
    let mut md = Der::new(mac_data);
    let mut digest_info = Der::new(md.one(0x30).ok_or_else(bad)?);
    let mut alg = Der::new(digest_info.one(0x30).ok_or_else(bad)?);
    let oid = alg.oid().ok_or_else(bad)?;
    let expected = digest_info.one(0x04).ok_or_else(bad)?;
    let salt = md.one(0x04).ok_or_else(bad)?;
    let iterations = match md.one(0x02) {
        Some(i) => int(i).ok_or_else(bad)?,
        None => 1,
    };
    let mut pass: Vec<u8> = password.encode_utf16().flat_map(u16::to_be_bytes).collect();
    pass.extend_from_slice(&[0, 0]);
    let ok = match oid.as_str() {
        "1.3.14.3.2.26" => hmac_check::<Sha1>(&pass, salt, iterations, content, expected),
        "2.16.840.1.101.3.4.2.1" => hmac_check::<Sha256>(&pass, salt, iterations, content, expected),
        "2.16.840.1.101.3.4.2.2" => hmac_check::<Sha384>(&pass, salt, iterations, content, expected),
        "2.16.840.1.101.3.4.2.3" => hmac_check::<Sha512>(&pass, salt, iterations, content, expected),
        // Other MAC kinds (PBMAC1): the decryption still catches a wrong password.
        _ => true,
    };
    if ok { Ok(()) } else { Err("Keystore password was incorrect".into()) }
}

fn hmac_check<D>(pass: &[u8], salt: &[u8], iterations: u32, content: &[u8], expected: &[u8]) -> bool
where
    D: Digest + sha2::digest::core_api::BlockSizeUser + Clone + sha2::digest::FixedOutputReset + Default,
    hmac::SimpleHmac<D>: hmac::Mac + hmac::digest::KeyInit,
{
    use hmac::Mac;
    let key = pkcs12_kdf::<D>(pass, salt, iterations, 3, <D as Digest>::output_size());
    let mut m = <hmac::SimpleHmac<D> as hmac::digest::KeyInit>::new_from_slice(&key).expect("any key size");
    m.update(content);
    m.verify_slice(expected).is_ok()
}

/// RFC 7292 appendix B.2.
fn pkcs12_kdf<D: Digest + sha2::digest::core_api::BlockSizeUser>(pass: &[u8], salt: &[u8], iterations: u32, id: u8, n: usize) -> Vec<u8> {
    let v = D::block_size();
    let u = <D as Digest>::output_size();
    let fill = |s: &[u8]| -> Vec<u8> {
        if s.is_empty() {
            return Vec::new();
        }
        let len = v * s.len().div_ceil(v);
        (0..len).map(|i| s[i % s.len()]).collect()
    };
    let mut i_buf = fill(salt);
    i_buf.extend(fill(pass));
    let d = vec![id; v];
    let mut out = Vec::with_capacity(n.div_ceil(u) * u);
    while out.len() < n {
        let mut a = D::new().chain_update(&d).chain_update(&i_buf).finalize().to_vec();
        for _ in 1..iterations {
            a = D::digest(&a).to_vec();
        }
        out.extend_from_slice(&a);
        if out.len() >= n {
            break;
        }
        let b: Vec<u8> = (0..v).map(|k| a[k % u]).collect();
        for block in i_buf.chunks_exact_mut(v) {
            let mut carry = 1u16;
            for k in (0..v).rev() {
                let sum = block[k] as u16 + b[k] as u16 + carry;
                block[k] = sum as u8;
                carry = sum >> 8;
            }
        }
    }
    out.truncate(n);
    out
}

fn int(v: &[u8]) -> Option<u32> {
    let v = match v {
        [0, rest @ ..] => rest,
        v => v,
    };
    if v.len() > 4 {
        return None;
    }
    Some(v.iter().fold(0u32, |a, b| (a << 8) | *b as u32))
}

/// A DER reader over one level of a structure.
struct Der<'a>(&'a [u8]);

impl<'a> Der<'a> {
    fn new(b: &'a [u8]) -> Der<'a> {
        Der(b)
    }

    /// The next element's tag and contents.
    fn next(&mut self) -> Option<(u8, &'a [u8])> {
        let b = self.0;
        let (&tag, rest) = b.split_first()?;
        let (&first, rest) = rest.split_first()?;
        let (len, rest) = if first < 0x80 {
            (first as usize, rest)
        } else {
            let n = (first & 0x7f) as usize;
            if n == 0 || n > 4 || rest.len() < n {
                return None;
            }
            (rest[..n].iter().fold(0usize, |a, b| (a << 8) | *b as usize), &rest[n..])
        };
        if rest.len() < len {
            return None;
        }
        self.0 = &rest[len..];
        Some((tag, &rest[..len]))
    }

    /// The next element if it has this tag.
    fn one(&mut self, tag: u8) -> Option<&'a [u8]> {
        let save = self.0;
        match self.next() {
            Some((t, v)) if t == tag => Some(v),
            _ => {
                self.0 = save;
                None
            }
        }
    }

    fn oid(&mut self) -> Option<String> {
        let v = self.one(0x06)?;
        let (&first, rest) = v.split_first()?;
        let mut parts = vec![(first / 40).min(2) as u64, first as u64 - 40 * (first / 40).min(2) as u64];
        let mut acc = 0u64;
        for &b in rest {
            acc = (acc << 7) | (b & 0x7f) as u64;
            if b & 0x80 == 0 {
                parts.push(acc);
                acc = 0;
            }
        }
        Some(parts.iter().map(u64::to_string).collect::<Vec<_>>().join("."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 7292 key derivation against a known answer (from OpenSSL's test vectors:
    /// password "smeg", salt 0A58CF64530D823F, id 1, 1 iteration, SHA-1, 24 bytes).
    #[test]
    fn key_derivation_matches_openssl() {
        let mut pass: Vec<u8> = "smeg".encode_utf16().flat_map(u16::to_be_bytes).collect();
        pass.extend_from_slice(&[0, 0]);
        let salt = [0x0A, 0x58, 0xCF, 0x64, 0x53, 0x0D, 0x82, 0x3F];
        let key = pkcs12_kdf::<Sha1>(&pass, &salt, 1, 1, 24);
        let hex: String = key.iter().map(|b| format!("{b:02X}")).collect();
        assert_eq!(hex, "8AAAE6297B6CB04642AB5B077851284EB7128F1A2A7FBCA3");
    }

    #[test]
    fn object_ids_are_read() {
        let der = [0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01];
        assert_eq!(Der::new(&der).oid().as_deref(), Some(DATA));
    }
}
