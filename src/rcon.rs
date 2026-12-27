//! Remote console: the Source RCON protocol vanilla speaks (`enable-rcon`).
//!
//! Packets are `i32 length, i32 id, i32 type, body\0\0`, little-endian. A client logs in
//! with type 3 and the password, then sends commands as type 2; replies are type 0, split
//! into pieces of 4096 characters like vanilla's.

use crate::game::GameHandle;
use crate::net::door::{Door, Ticket};
use std::io;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const LOGIN: i32 = 3;
const COMMAND: i32 = 2;
const AUTH_RESPONSE: i32 = 2;
const RESPONSE: i32 = 0;
const MAX_PACKET: usize = 1460;
const MAX_REPLY: usize = 4096;
/// Connections without the password (yet): from one address, and in all; how long they may
/// stay, how long each waits after a wrong password, and how many it may try.
const DOOR_EACH: usize = 16;
const DOOR_ALL: usize = 128;
const LOGIN_TIME: Duration = Duration::from_secs(30);
const WRONG_PAUSE: Duration = Duration::from_millis(500);
const MAX_WRONG: u32 = 5;

pub async fn listen(bind: &str, password: String, game: GameHandle) -> io::Result<std::net::SocketAddr> {
    let listener: TcpListener = crate::upgrade::tcp_listener("rcon", bind).await?;
    let addr = listener.local_addr()?;
    let door = Door::new(DOOR_EACH, DOOR_ALL);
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
            let Ok((sock, peer)) = accepted else {
                // (Out of file handles, say: it does not pass at once.)
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let Some(ticket) = door.ticket(peer.ip()) else { continue };
            let (password, game) = (password.clone(), game.clone());
            tokio::spawn(async move {
                log::info!("RCON connection from {peer}");
                if let Err(e) = client(sock, ticket, &password, &game).await {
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

/// An answer in the pieces it is sent in, at least one. Java counts in UTF-16. A piece with more to
/// follow is never shorter than the 4096 bytes some programs tell that by.
fn pieces(text: &str) -> Vec<&str> {
    let (mut out, mut start, mut units) = (Vec::new(), 0, 0);
    for (i, c) in text.char_indices() {
        if units >= MAX_REPLY {
            out.push(&text[start..i]);
            (start, units) = (i, 0);
        }
        units += c.len_utf16();
    }
    out.push(&text[start..]);
    out
}

/// Whether two passwords are the same, in a time that does not tell how much of them is.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

/// One packet, without its length.
async fn read(sock: &mut TcpStream) -> io::Result<Vec<u8>> {
    let len = sock.read_i32_le().await? as usize;
    if !(10..=MAX_PACKET).contains(&len) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad packet length"));
    }
    let mut buf = vec![0; len];
    sock.read_exact(&mut buf).await?;
    Ok(buf)
}

/// `ticket`: its place among those without the password.
async fn client(mut sock: TcpStream, ticket: Ticket, password: &str, game: &GameHandle) -> io::Result<()> {
    let (mut authed, mut wrong, mut ticket) = (false, 0, Some(ticket));
    let until = tokio::time::Instant::now() + LOGIN_TIME;
    loop {
        let next = async { if authed { read(&mut sock).await } else { tokio::time::timeout_at(until, read(&mut sock)).await? } };
        let buf = tokio::select! {
            biased;
            b = next => b?,
            _ = crate::upgrade::handed_over() => return Ok(()),
        };
        let id = i32::from_le_bytes(buf[0..4].try_into().unwrap());
        let ty = i32::from_le_bytes(buf[4..8].try_into().unwrap());
        let body = &buf[8..];
        let end = body.iter().position(|&c| c == 0).unwrap_or(body.len());
        let text = String::from_utf8_lossy(&body[..end]).into_owned();
        match ty {
            LOGIN => {
                authed = !password.is_empty() && same(&text, password);
                if authed {
                    ticket = None;
                } else {
                    // (One who had the password and gives it up has no place at the door.)
                    wrong += 1;
                    tokio::time::sleep(WRONG_PAUSE).await;
                }
                send(&mut sock, if authed { id } else { -1 }, AUTH_RESPONSE, "").await?;
                if !authed && (wrong >= MAX_WRONG || ticket.is_none()) {
                    return Ok(());
                }
            }
            COMMAND if authed => {
                // Vanilla's RCON source appends each message to one buffer, with nothing between.
                // `upgrade` is Flint's own: hand the server to the new binary on disk, which
                // is never one that is named here.
                let out = match crate::upgrade::is_command(&text) {
                    Some(exe) => match crate::upgrade::run_from_afar(exe).await {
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
    use super::{pieces, same};

    #[test]
    fn passwords_are_compared_whole() {
        assert!(same("secret", "secret"));
        assert!(!same("secret", "secreT") && !same("secret", "secre") && !same("", "s"));
    }

    #[test]
    fn long_answers_go_in_pieces_of_4096_characters() {
        assert_eq!(pieces(""), [""]);
        assert_eq!(pieces("abc"), ["abc"]);
        let long = "é".repeat(4097);
        assert_eq!(pieces(&long).iter().map(|p| p.chars().count()).collect::<Vec<_>>(), [4096, 1]);
        assert_eq!(pieces(&long[..4096 * 2]).len(), 1);
        // Two halves of one character stay together, and no piece looks like the last one before it is.
        let smile = format!("{}😀b", "a".repeat(4095));
        assert_eq!(pieces(&smile).iter().map(|p| p.len()).collect::<Vec<_>>(), [4099, 1]);
    }
}
