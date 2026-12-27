//! Channels on which plugins and mods in Java players' games talk (`server.open-mod-channel`).
//!
//! They are the game's own custom payload packets: a name (`distant_horizons:msg`) and bytes that
//! mean something to the mod. Which channels a side listens to it tells the other on the channel
//! `minecraft:register`, the names with a zero byte between them, as Bukkit's servers and the mod
//! loaders have always done.

use parking_lot::Mutex;
use std::collections::{BTreeMap, HashSet};

pub const REGISTER: &str = "minecraft:register";
const UNREGISTER: &str = "minecraft:unregister";
/// Channels one plugin may open.
pub const CHANNELS_MAX: usize = 32;
/// The most the game takes at once (`ClientboundCustomPayloadPacket.MAX_PAYLOAD_SIZE`).
pub const DATA_MAX: usize = 1 << 20;
/// Channels a client may say it listens to.
const LISTENS_MAX: usize = 1024;

/// The open channels, each with how many plugins have it.
static OPEN: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());

/// A plugin's hold on a channel: it is open until all of them are gone.
pub struct Open(String);

impl Drop for Open {
    fn drop(&mut self) {
        let mut open = OPEN.lock();
        if let Some(n) = open.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                open.remove(&self.0);
            }
        }
    }
}

/// Open a channel for a plugin. True: nobody had it before.
pub fn open(channel: &str) -> Result<(Open, bool), String> {
    if !is_channel(channel) {
        return Err(format!("\"{channel}\" is no name for a channel: it is like my_mod:news"));
    }
    if channel.starts_with("minecraft:") || channel.starts_with("flint:") {
        return Err(format!("{channel} belongs to the server"));
    }
    let mut open = OPEN.lock();
    let n = open.entry(channel.into()).or_insert(0);
    *n += 1;
    Ok((Open(channel.into()), *n == 1))
}

fn is_channel(name: &str) -> bool {
    let fine = |s: &str, more: &str| !s.is_empty() && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.') || more.as_bytes().contains(&b));
    name.len() <= 256 && name.split_once(':').is_some_and(|(space, path)| fine(space, "") && fine(path, "/"))
}

/// The open channels as the other side is told of them. None when there are none.
pub fn open_channels() -> Option<Vec<u8>> {
    let open = OPEN.lock();
    (!open.is_empty()).then(|| open.keys().cloned().collect::<Vec<_>>().join("\0").into_bytes())
}

/// Whether the game wants to hear of what comes on this channel.
pub fn heard(channel: &str) -> bool {
    matches!(channel, REGISTER | UNREGISTER) || OPEN.lock().contains_key(channel)
}

pub fn list(channels: &[String]) -> Vec<u8> {
    channels.join("\0").into_bytes()
}

/// The channels a client listens to after it said this, if it was about that.
pub fn listens(before: &[String], channel: &str, data: &[u8]) -> Option<Vec<String>> {
    let on = match channel {
        REGISTER => true,
        UNREGISTER => false,
        _ => return None,
    };
    // (From the back: a name said twice counts where it was said last.)
    let mut said = HashSet::new();
    let mut new: Vec<&str> = data.split(|b| *b == 0).rev().filter_map(|n| std::str::from_utf8(n).ok()).filter(|n| is_channel(n) && said.insert(*n)).collect();
    new.reverse();
    let mut now: Vec<String> = before.iter().filter(|n| !said.contains(n.as_str())).cloned().collect();
    if on {
        now.extend(new.iter().take(LISTENS_MAX.saturating_sub(now.len())).map(|n| n.to_string()));
    }
    Some(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_are_open_while_a_plugin_has_them() {
        let (a, new) = open("mods_test:one").unwrap();
        assert!(new && heard("mods_test:one") && !heard("mods_test:two"));
        let (b, new) = open("mods_test:one").unwrap();
        assert!(!new);
        drop(a);
        assert!(heard("mods_test:one"));
        assert!(open_channels().unwrap().windows(13).any(|w| w == b"mods_test:one"));
        drop(b);
        assert!(!heard("mods_test:one"));
        for no in ["", "one", "One:two", "a:", ":b", "a:b c", "minecraft:brand", "flint:hello"] {
            assert!(open(no).is_err(), "{no}");
        }
    }

    #[test]
    fn a_client_says_what_it_listens_to() {
        let known = listens(&[], REGISTER, b"a:b\0c:d/e\0not one\0a:b").unwrap();
        assert_eq!(known, ["c:d/e", "a:b"]);
        assert_eq!(listens(&known, REGISTER, &list(&["x:y".into()])).unwrap(), ["c:d/e", "a:b", "x:y"]);
        assert_eq!(listens(&known, UNREGISTER, b"c:d/e").unwrap(), ["a:b"]);
        assert!(listens(&known, "a:b", b"hello").is_none());
        // Many names at once.
        let many: Vec<String> = (0..5000).map(|n| format!("a:{n}")).collect();
        let known = listens(&known, REGISTER, &list(&many)).unwrap();
        assert_eq!((known.len(), known[2].as_str(), known[1023].as_str()), (LISTENS_MAX, "a:0", "a:1021"));
        assert_eq!(listens(&known, UNREGISTER, &list(&many)).unwrap(), ["c:d/e", "a:b"]);
    }
}
