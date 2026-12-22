//! The client's half of a login to an online mode server (26.4).

use crate::keys::{SessionKeys, parse_x25519_spki, x25519_spki};
use std::io::{Error, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Answer the server's key: this client's public key (X.509) and what both sides now share.
pub fn answer(server_name: &str, server_public: &[u8], salt: i64, name: &str, protocol: i32, authenticate: bool) -> Option<([u8; 44], SessionKeys)> {
    use ring::agreement::{EphemeralPrivateKey, UnparsedPublicKey, X25519, agree_ephemeral};
    let private = EphemeralPrivateKey::generate(&X25519, &ring::rand::SystemRandom::new()).ok()?;
    let public = x25519_spki(&private.compute_public_key().ok()?.as_ref().try_into().ok()?);
    let peer = UnparsedPublicKey::new(&X25519, parse_x25519_spki(server_public)?);
    let shared = agree_ephemeral(private, &peer, |s| s.to_vec()).ok()?;
    Some((public, SessionKeys::derive(&shared, server_name, server_public, name, &public, protocol, salt, authenticate)))
}

/// Tell the stand-in for Mojang's session server at `host` that `name` joins `server_id`.
pub async fn allow(host: &str, name: &str, server_id: &str) -> Result<()> {
    let uuid = format!("{:032x}", fastrand::u128(..));
    let mut s = tokio::net::TcpStream::connect(host).await?;
    s.write_all(format!("GET /allow?name={name}&uuid={uuid}&serverId={server_id} HTTP/1.0\r\nHost: {host}\r\n\r\n").as_bytes()).await?;
    let mut answer = String::new();
    s.read_to_string(&mut answer).await?;
    let status = answer.split(' ').nth(1).unwrap_or("");
    if status.starts_with('2') { Ok(()) } else { Err(Error::other(format!("the session stand-in answered {status}"))) }
}
