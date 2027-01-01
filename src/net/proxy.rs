//! Behind a proxy that makes one network out of several servers: Velocity for Java, WaterdogPE for
//! Bedrock (docs/proxies.md). The proxy has checked who a player is, and every connection comes from
//! it, so what it says of them has to be taken for true. Both are off until the owner says how the
//! proxy is known:
//!
//! - Velocity signs what it says of a player with a secret that both have ("modern" forwarding).
//! - WaterdogPE has nothing of the kind: it is known by the address it connects from.

use std::net::IpAddr;

use uuid::Uuid;

use super::buf::{DResult, DecodeError, Put, Reader};
use crate::java::auth::Property;
#[cfg(test)]
use crate::java::packets::JavaPut;

/// The channel on which Velocity is asked who a player is.
pub const ASKS: &str = "velocity:player_info";
/// The newest form of an answer that is understood here. (1 says who the player is, 2 and 3 add a key for the
/// chat of games older than 1.19.3, and 4 is 1 for those that send their key later, which all do that can join.)
const NEWEST: u8 = 4;
/// What a signature takes, ahead of what is signed.
const SIGNATURE: usize = 32;
/// More than any player's account has.
const MOST_PROPERTIES: i32 = 16;

/// Who Velocity says a player is.
#[derive(Debug, PartialEq)]
pub struct Forwarded {
    pub address: IpAddr,
    pub uuid: Uuid,
    pub name: String,
    pub properties: Vec<Property>,
}

/// Why an answer does not count.
#[derive(Debug, PartialEq)]
pub enum Refused {
    /// Whoever it is knows nothing of the question: a player's own game, or a proxy that is not
    /// set up for it.
    NotAProxy,
    /// It is not signed with the secret.
    WrongSecret,
    /// The secret is right, and what it signs makes no sense.
    Unclear(&'static str),
}

/// The question: what it is about, and what is asked.
pub fn question(b: &mut Vec<u8>, number: i32) {
    b.var(number);
    b.str(ASKS);
    b.u8(NEWEST);
}

/// What came back to the question of this number.
pub fn answer(data: &[u8], number: i32, secret: &str) -> Result<Forwarded, Refused> {
    let mut r = Reader::new(data);
    let about = r.var().and_then(|n| Ok((n, r.bool()?)));
    match about {
        Ok((n, true)) if n == number => {}
        _ => return Err(Refused::NotAProxy),
    }
    let signature = r.take(SIGNATURE).map_err(|_| Refused::NotAProxy)?;
    let said = r.rest();
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
    // (It compares in a time that says nothing of where they differ.)
    ring::hmac::verify(&key, said, signature).map_err(|_| Refused::WrongSecret)?;
    read(&mut Reader::new(said)).map_err(|e| Refused::Unclear(e.0))
}

fn read(r: &mut Reader) -> DResult<Forwarded> {
    if !(1..=NEWEST as i32).contains(&r.var()?) {
        return Err(DecodeError("a form of answer that is not known"));
    }
    // (An IPv6 address of the local network names the card it came by: `fe80::1%eth0`.)
    let address = r.str(128)?.split('%').next().unwrap_or_default().parse::<IpAddr>().map_err(|_| DecodeError("no address"))?.to_canonical();
    let uuid = Uuid::from_slice(r.take(16)?).map_err(|_| DecodeError("no UUID"))?;
    let name = r.str(16)?.to_string();
    if name.encode_utf16().count() > 16 {
        return Err(DecodeError("a name that is too long"));
    }
    let count = r.var()?;
    if !(0..=MOST_PROPERTIES).contains(&count) {
        return Err(DecodeError("too many properties"));
    }
    let mut properties = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let (name, value) = (r.str(64)?.to_string(), r.str(32767)?.to_string());
        let signature = if r.bool()? { Some(r.str(1024)?.to_string()) } else { None };
        properties.push(Property { name, value, signature });
    }
    // (What follows in the forms 2 and 3 is for games that cannot join.)
    Ok(Forwarded { address, uuid, name, properties })
}

/// Whether the target of a transfer is no address but a server's name in the proxy's list (`lobby`).
pub fn names_a_server(host: &str) -> bool {
    !host.contains(['.', ':']) && !host.eq_ignore_ascii_case("localhost")
}

/// The plugin message that has Velocity take the player to another of its servers. (Java's `writeUTF`; Velocity
/// names its servers in plain letters.)
pub fn connect(b: &mut Vec<u8>, server: &str) {
    b.str("bungeecord:main");
    for part in ["Connect", server] {
        b.u16_be(part.len() as u16);
        b.bytes(part.as_bytes());
    }
}

/// Whom a Bedrock connection is from, as far as its address tells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// A player's game: there is no proxy.
    Player,
    /// The proxy: who the player is it says.
    Proxy,
    /// Players come through a proxy, and this is not it.
    Stranger,
}

/// Addresses and networks, as settings list them: `10.0.0.5, 10.1.0.0/24`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Addresses(Vec<(IpAddr, u8)>);

impl Addresses {
    /// A list that is not understood is an error, not an empty list: nobody should believe that
    /// their server is closed when it is open.
    pub fn read(text: &str) -> Result<Addresses, String> {
        text.split(',').map(str::trim).filter(|s| !s.is_empty()).map(one).collect::<Result<_, _>>().map(Addresses)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Who is there at `ip`. `shown`: that it is their address is certain, or will be before they are in the game.
    pub fn from(&self, ip: IpAddr, shown: bool) -> Origin {
        match self.is_empty() {
            true => Origin::Player,
            false if shown && self.has(ip) => Origin::Proxy,
            false => Origin::Stranger,
        }
    }

    pub fn has(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        self.0.iter().any(|&(net, bits)| match (net, ip) {
            (IpAddr::V4(n), IpAddr::V4(ip)) => (n.to_bits() ^ ip.to_bits()).leading_zeros() >= bits as u32,
            (IpAddr::V6(n), IpAddr::V6(ip)) => (n.to_bits() ^ ip.to_bits()).leading_zeros() >= bits as u32,
            _ => false,
        })
    }
}

fn one(s: &str) -> Result<(IpAddr, u8), String> {
    let (ip, bits) = s.split_once('/').map_or((s, None), |(ip, bits)| (ip, Some(bits)));
    let ip = ip.trim().parse::<IpAddr>().map_err(|_| format!("\"{s}\" is no address (like 10.0.0.5) and no network (like 10.0.0.0/24)"))?.to_canonical();
    let (least, most) = if ip.is_ipv4() { (8, 32) } else { (32, 128) };
    let bits = match bits {
        None => most,
        Some(b) => b.trim().parse::<u8>().ok().filter(|b| *b <= most).ok_or_else(|| format!("\"{s}\": what follows the / is a number up to {most}"))?,
    };
    // Whoever is in the list says who players are. Half the internet is a slip of the pen.
    if bits < least || ip.is_unspecified() {
        return Err(format!("\"{s}\" takes in too much of the internet: list the addresses of the proxies"));
    }
    Ok((ip, bits))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// What Velocity answers, as its `PlayerDataForwarding` writes it.
    pub(crate) fn velocity_says(number: i32, secret: &str, form: i32, address: &str, name: &str, properties: &[(&str, &str, Option<&str>)]) -> Vec<u8> {
        let mut said = Vec::new();
        said.var(form);
        said.str(address);
        said.uuid(&Uuid::from_u128(7));
        said.str(name);
        said.var(properties.len() as i32);
        for (name, value, signature) in properties {
            said.str(name);
            said.str(value);
            said.bool(signature.is_some());
            signature.iter().for_each(|s| said.str(s));
        }
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
        let mut b = Vec::new();
        b.var(number);
        b.bool(true);
        b.bytes(ring::hmac::sign(&key, &said).as_ref());
        b.bytes(&said);
        b
    }

    #[test]
    fn velocity_says_who_a_player_is() {
        let skin = [("textures", "abc", Some("xyz")), ("more", "", None)];
        for (form, address, is) in [(1, "203.0.113.9", "203.0.113.9"), (4, "fe80::1%eth0", "fe80::1"), (4, "::ffff:203.0.113.9", "203.0.113.9")] {
            let who = answer(&velocity_says(5, "secret", form, address, "Alex", &skin), 5, "secret").unwrap();
            assert_eq!((who.address, who.uuid, who.name.as_str()), (is.parse().unwrap(), Uuid::from_u128(7), "Alex"));
            let property = |name: &str, value: &str, s: Option<&str>| Property { name: name.into(), value: value.into(), signature: s.map(String::from) };
            assert_eq!(who.properties, [property("textures", "abc", Some("xyz")), property("more", "", None)]);
        }
    }

    #[test]
    fn nobody_else_does() {
        let good = velocity_says(5, "secret", 4, "203.0.113.9", "Alex", &[]);
        assert_eq!(answer(&good, 5, "other"), Err(Refused::WrongSecret));
        // An answer to another question, a game's own ("not understood"), and nothing.
        assert_eq!(answer(&good, 6, "secret"), Err(Refused::NotAProxy));
        assert_eq!(answer(&[5, 0], 5, "secret"), Err(Refused::NotAProxy));
        assert_eq!(answer(&[], 5, "secret"), Err(Refused::NotAProxy));
        // Not one byte may change, and none be missing.
        for i in 2..good.len() {
            let mut b = good.clone();
            b[i] ^= 1;
            assert_eq!(answer(&b, 5, "secret"), Err(Refused::WrongSecret));
            assert!(answer(&good[..i], 5, "secret").is_err());
        }
        // Signed, but not to be understood.
        for (form, address, name) in [(5, "203.0.113.9", "Alex"), (0, "203.0.113.9", "Alex"), (4, "nowhere", "Alex"), (4, "203.0.113.9", "a name that is too long")] {
            assert!(matches!(answer(&velocity_says(5, "secret", form, address, name, &[]), 5, "secret"), Err(Refused::Unclear(_))), "{form} {address} {name}");
        }
        let many = [("a", "b", None); 17];
        assert!(matches!(answer(&velocity_says(5, "secret", 4, "203.0.113.9", "Alex", &many), 5, "secret"), Err(Refused::Unclear(_))));
    }

    #[test]
    fn lists_of_addresses_are_read() {
        let list = Addresses::read(" 10.0.0.5, 192.168.4.0/22 ,2001:db8:1::/48,::1,, ::ffff:203.0.113.9").unwrap();
        let has = |ip: &str| list.has(ip.parse().unwrap());
        for ip in ["10.0.0.5", "::ffff:10.0.0.5", "192.168.4.1", "192.168.7.255", "2001:db8:1:ffff::1", "::1", "203.0.113.9"] {
            assert!(has(ip), "{ip}");
        }
        for ip in ["10.0.0.4", "192.168.8.0", "192.168.3.255", "2001:db8:2::1", "::2", "127.0.0.1", "203.0.113.8"] {
            assert!(!has(ip), "{ip}");
        }
        let from = |ip: &str, shown| list.from(ip.parse().unwrap(), shown);
        assert_eq!((from("10.0.0.5", true), from("10.0.0.5", false), from("10.0.0.4", true)), (Origin::Proxy, Origin::Stranger, Origin::Stranger));
        assert!(Addresses::read(" , ").unwrap().is_empty());
        assert_eq!(Addresses::default().from("10.0.0.5".parse().unwrap(), true), Origin::Player);
        for bad in ["proxy.example.org", "10.0.0.5:19132", "10.0.0.0/33", "10.0.0.0/", "0.0.0.0", "0.0.0.0/0", "::/0", "10.0.0.0/7", "2001::/16", "10.0.0.5 10.0.0.6"] {
            assert!(Addresses::read(bad).is_err(), "{bad}");
        }
    }
}
