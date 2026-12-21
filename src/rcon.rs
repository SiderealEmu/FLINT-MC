//! Remote console: the Source RCON protocol vanilla speaks (`enable-rcon`).
//!
//! Packets are `i32 length, i32 id, i32 type, body\0\0`, little-endian. A client logs in
//! with type 3 and the password, then sends commands as type 2; replies are type 0, split
//! into 4096-byte pieces like vanilla's.

use crate::game::GameHandle;
use std::io;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const LOGIN: i32 = 3;
const COMMAND: i32 = 2;
const AUTH_RESPONSE: i32 = 2;
const RESPONSE: i32 = 0;
const MAX_PACKET: usize = 1460;
const MAX_REPLY: usize = 4096;

pub async fn listen(bind: &str, password: String, game: GameHandle) -> io::Result<std::net::SocketAddr> {
    let listener: TcpListener = crate::upgrade::tcp_listener("rcon", bind).await?;
    let addr = listener.local_addr()?;
    tokio::spawn(async move {
        let mut gate = crate::upgrade::gate();
        loop {
            if !crate::upgrade::accepting(&mut gate).await {
                return;
            }
            let accepted = tokio::select! {
                r = listener.accept() => r,
                _ = gate.changed() => continue,
            };
            let Ok((sock, peer)) = accepted else { continue };
            let (password, game) = (password.clone(), game.clone());
            tokio::spawn(async move {
                log::info!("RCON connection from {peer}");
                if let Err(e) = client(sock, &password, &game).await {
                    log::debug!("RCON {peer}: {e}");
                }
            });
        }
    });
    Ok(addr)
}

async fn send(sock: &mut TcpStream, id: i32, ty: i32, body: &str) -> io::Result<()> {
    let mut b = Vec::with_capacity(14 + body.len());
    b.extend_from_slice(&((10 + body.len()) as i32).to_le_bytes());
    b.extend_from_slice(&id.to_le_bytes());
    b.extend_from_slice(&ty.to_le_bytes());
    b.extend_from_slice(body.as_bytes());
    b.extend_from_slice(&[0, 0]);
    sock.write_all(&b).await
}

async fn client(mut sock: TcpStream, password: &str, game: &GameHandle) -> io::Result<()> {
    let mut authed = false;
    loop {
        let len = sock.read_i32_le().await? as usize;
        if !(10..=MAX_PACKET).contains(&len) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "bad packet length"));
        }
        let mut buf = vec![0; len];
        sock.read_exact(&mut buf).await?;
        let id = i32::from_le_bytes(buf[0..4].try_into().unwrap());
        let ty = i32::from_le_bytes(buf[4..8].try_into().unwrap());
        let body = &buf[8..];
        let end = body.iter().position(|&c| c == 0).unwrap_or(body.len());
        let text = String::from_utf8_lossy(&body[..end]).into_owned();
        match ty {
            LOGIN => {
                authed = !password.is_empty() && text == password;
                send(&mut sock, if authed { id } else { -1 }, AUTH_RESPONSE, "").await?;
            }
            COMMAND if authed => {
                // Vanilla's RCON source appends each message to one buffer, with nothing between.
                // `upgrade` is Flint's own: hand the server to the new binary on disk.
                let out = match crate::upgrade::is_command(&text) {
                    Some(exe) => match crate::upgrade::run(exe).await {
                        Ok(msg) => msg,
                        Err(e) => format!("Update failed, still running the old version: {e}"),
                    },
                    None if crate::upgrade::is_handed_over() => "This connection belongs to the previous server process; connect again".to_string(),
                    None => game.server_command(text, true).await.concat(),
                };
                if out.is_empty() {
                    send(&mut sock, id, RESPONSE, "").await?;
                }
                let mut rest = out.as_str();
                while !rest.is_empty() {
                    let mut cut = rest.len().min(MAX_REPLY);
                    while !rest.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    send(&mut sock, id, RESPONSE, &rest[..cut]).await?;
                    rest = &rest[cut..];
                }
            }
            _ => send(&mut sock, -1, AUTH_RESPONSE, "").await?,
        }
    }
}
