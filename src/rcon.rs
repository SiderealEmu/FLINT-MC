//! Remote console: the Source RCON protocol vanilla speaks (`enable-rcon`).
//!
//! Packets are `i32 length, i32 id, i32 type, body\0\0`, little-endian. A client logs in
//! with type 3 and the password, then sends commands as type 2; replies are type 0, split
//! into pieces of 4096 characters like vanilla's.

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

/// An answer in the pieces it is sent in, at least one. Java counts in UTF-16.
fn pieces(text: &str) -> Vec<&str> {
    let (mut out, mut start, mut units) = (Vec::new(), 0, 0);
    for (i, c) in text.char_indices() {
        if units + c.len_utf16() > MAX_REPLY {
            out.push(&text[start..i]);
            (start, units) = (i, 0);
        }
        units += c.len_utf16();
    }
    out.push(&text[start..]);
    out
}

async fn client(mut sock: TcpStream, password: &str, game: &GameHandle) -> io::Result<()> {
    let mut authed = false;
    loop {
        let len = tokio::select! {
            biased;
            n = sock.read_i32_le() => n? as usize,
            _ = crate::upgrade::handed_over() => return Ok(()),
        };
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
                        Err(e) => crate::upgrade::failed(&e),
                    },
                    None if crate::upgrade::is_handed_over() => "This connection belongs to the previous server process; connect again".to_string(),
                    None => game.server_command(text, true).await.concat(),
                };
                for piece in pieces(&out) {
                    send(&mut sock, id, RESPONSE, piece).await?;
                }
                // (The next one to connect reaches the server that runs the game now. A program
                // that keeps its connection would not notice otherwise.)
                if crate::upgrade::is_handed_over() {
                    return Ok(());
                }
            }
            COMMAND => send(&mut sock, -1, AUTH_RESPONSE, "").await?,
            // Clients send one of these after a command, to see where its answer ends.
            _ => send(&mut sock, id, RESPONSE, &format!("Unknown request {ty:x}")).await?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pieces;

    #[test]
    fn long_answers_go_in_pieces_of_4096_characters() {
        assert_eq!(pieces(""), [""]);
        assert_eq!(pieces("abc"), ["abc"]);
        let long = "é".repeat(4097);
        assert_eq!(pieces(&long).iter().map(|p| p.chars().count()).collect::<Vec<_>>(), [4096, 1]);
        assert_eq!(pieces(&long[..4096 * 2]).len(), 1);
        // Two halves of one character stay together.
        let smile = format!("{}😀", "a".repeat(4095));
        assert_eq!(pieces(&smile).iter().map(|p| p.len()).collect::<Vec<_>>(), [4095, 4]);
    }
}
