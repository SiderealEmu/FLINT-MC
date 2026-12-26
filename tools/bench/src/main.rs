//! flint-bench: N Java Edition (protocol 779) bots that join a server,
//! answer keep-alives, acknowledge chunk batches and walk around.
//!
//! usage: flint-bench <host:port> <bots> <seconds> [mode] [join_interval_ms] [name_prefix]
//!                    [session host:port]
//!
//! The last one is for a server in online mode: tools/fake_services.py, which stands in for
//! Mojang's session server (Flint: `[java] session_server = "http://host:port"`).
//!
//! Bots are named <name_prefix>0, <name_prefix>1, ... (default prefix "bot"). A server keeps
//! each name's last position, so give every run on the same world its own prefix.
//!
//! FLINT_BENCH_VIEW: the view distance every bot asks for (default 10).
//! FLINT_BENCH_MIXES: set, the first bot tells which packets came to it together.
//! FLINT_BENCH_DUMP: a file to which the first bot writes every packet it gets: the bytes it took on the wire and its
//! length (4 bytes each, little endian), then the packet itself.
//!
//! Modes:
//!   walk             circles on the ground where the server put the bot (default)
//!   run              the same circles, sprinting and jumping all the way as players do to travel
//!   explore          a straight line on the ground at 10 blocks/s (flat worlds)
//!   hover[:H]        rises H blocks (default 30) above its spawn point, then circles in the
//!                    air; for generated terrain, needs a creative-mode server
//!   home[:R]         rises 30 blocks as well, then goes about as somebody does who works
//!                    around one place: walks to one spot after another within R blocks
//!                    (default 24) and rests a while at each; the same way for the same name
//!   fly[:Y[:SPEED]]  rises to height Y (default 280), then flies a straight line at SPEED
//!                    blocks/s (default 10); needs a creative-mode server
//!   build            flies to a plot of its own, then places and breaks blocks there, ten a
//!                    second (flat worlds, needs a creative-mode server)

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Flint's own stream cipher and key exchange.
#[path = "../../../src/java/cfb8.rs"]
#[allow(dead_code)] // what only a server needs
mod cfb8;
#[path = "../../../src/java/keys.rs"]
#[allow(dead_code)] // the server's half
mod keys;
mod login;

use cfb8::Cfb8;

const PROTOCOL: i32 = 779;

/// With FLINT_BENCH_MIXES set: which packets came to the first bot together, and how often (once
/// 25 seconds have gone by). What a tick has to say comes at once, or not at all.
struct Mixes {
    on: bool,
    start: Instant,
    last: Instant,
    now: std::collections::BTreeSet<i32>,
    seen: std::collections::HashMap<Vec<i32>, u32>,
}

impl Mixes {
    fn new(name: &str) -> Mixes {
        let digits = name.trim_start_matches(|c: char| !c.is_ascii_digit());
        let on = std::env::var_os("FLINT_BENCH_MIXES").is_some() && digits.parse() == Ok(0);
        Mixes { on, start: Instant::now(), last: Instant::now(), now: Default::default(), seen: Default::default() }
    }

    fn came(&mut self, id: i32) {
        if !self.on || self.start.elapsed().as_secs() < 25 {
            return;
        }
        if self.last.elapsed().as_millis() > 8 && !self.now.is_empty() {
            *self.seen.entry(std::mem::take(&mut self.now).into_iter().collect()).or_default() += 1;
        }
        self.last = Instant::now();
        self.now.insert(id);
    }
}

impl Drop for Mixes {
    fn drop(&mut self) {
        let mut all: Vec<_> = self.seen.drain().collect();
        all.sort_by_key(|m| std::cmp::Reverse(m.1));
        let sum: u32 = all.iter().map(|m| m.1).sum();
        if sum > 0 {
            eprintln!("something came {sum} times");
            all.iter().take(40).for_each(|(ids, n)| eprintln!("{n:6} times together: {ids:?}"));
        }
    }
}

struct Stats {
    joined: AtomicUsize,
    failed: AtomicUsize,
    bytes: AtomicU64,
    packets: AtomicU64,
    chunks: AtomicU64,
    /// Position corrections the server sent after the first one (rejected moves).
    corrections: AtomicU64,
    join_ms: std::sync::Mutex<Vec<u64>>,
    /// Per bot: milliseconds from connecting to its first chunk, and to its VIEW_CHUNKS-th.
    first_chunk_ms: std::sync::Mutex<Vec<u64>>,
    view_ms: std::sync::Mutex<Vec<u64>>,
    /// Play-state packets and wire bytes (length prefix included, after compression) per packet id.
    by_id: [(AtomicU64, AtomicU64); 256],
}

impl Default for Stats {
    fn default() -> Self {
        Self {
            joined: AtomicUsize::new(0),
            failed: AtomicUsize::new(0),
            bytes: AtomicU64::new(0),
            packets: AtomicU64::new(0),
            chunks: AtomicU64::new(0),
            corrections: AtomicU64::new(0),
            join_ms: Default::default(),
            first_chunk_ms: Default::default(),
            view_ms: Default::default(),
            by_id: std::array::from_fn(|_| (AtomicU64::new(0), AtomicU64::new(0))),
        }
    }
}

/// Chunks that count as "the world has loaded": every server sends at least this many for
/// view distance 10 (a full square is 441, vanilla's rounded view a little less).
const VIEW_CHUNKS: u64 = 300;

#[derive(Clone, Copy)]
enum Mode {
    Walk,
    Run,
    Explore,
    Hover(f64),
    Home(f64),
    Fly(f64, f64),
    Build,
}

fn parse_mode(s: &str) -> Option<Mode> {
    let mut it = s.split(':');
    let num = |v: Option<&str>, d: f64| v.map(|x| x.parse().ok()).unwrap_or(Some(d));
    Some(match it.next()? {
        "walk" => Mode::Walk,
        "run" => Mode::Run,
        "explore" => Mode::Explore,
        "hover" => Mode::Hover(num(it.next(), 30.0)?),
        "home" => Mode::Home(num(it.next(), 24.0)?),
        "fly" => Mode::Fly(num(it.next(), 280.0)?, num(it.next(), 10.0)?),
        "build" => Mode::Build,
        _ => return None,
    })
}

/// A block position as packets have it.
fn block_pos(x: i64, y: i64, z: i64) -> [u8; 8] {
    ((x & 0x3ff_ffff) << 38 | (z & 0x3ff_ffff) << 12 | (y & 0xfff)).to_be_bytes()
}
/// The places a builder fills and empties again, seen from the middle of its plot.
const RING: [(i64, i64); 8] = [(-1, -2), (1, -2), (2, -1), (2, 1), (1, 2), (-1, 2), (-2, 1), (-2, -1)];

fn put_var(out: &mut Vec<u8>, v: i32) {
    let mut v = v as u32;
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}
fn put_str(out: &mut Vec<u8>, s: &str) {
    put_var(out, s.len() as i32);
    out.extend_from_slice(s.as_bytes());
}
fn get_var(b: &[u8], i: &mut usize) -> Option<i32> {
    let mut r = 0u32;
    for s in 0..5 {
        let c = *b.get(*i)?;
        *i += 1;
        r |= ((c & 0x7f) as u32) << (7 * s);
        if c & 0x80 == 0 {
            return Some(r as i32);
        }
    }
    None
}

struct Conn {
    enc: Option<Cfb8>,
    dec: Option<Cfb8>,
    s: TcpStream,
    buf: Vec<u8>,
    start: usize,
    threshold: Option<usize>,
    inflate: Decompress,
    deflate: Compress,
    out: Vec<u8>,
    stats: Arc<Stats>,
    dump: Option<std::io::BufWriter<std::fs::File>>,
}

impl Conn {
    fn queue(&mut self, id: i32, body: &[u8]) {
        let mut p = Vec::with_capacity(body.len() + 5);
        put_var(&mut p, id);
        p.extend_from_slice(body);
        match self.threshold {
            None => {
                put_var(&mut self.out, p.len() as i32);
                self.out.extend_from_slice(&p);
            }
            Some(t) if p.len() < t => {
                put_var(&mut self.out, p.len() as i32 + 1);
                self.out.push(0);
                self.out.extend_from_slice(&p);
            }
            Some(_) => {
                let mut z = Vec::with_capacity(p.len() + 64);
                self.deflate.reset();
                self.deflate.compress_vec(&p, &mut z, FlushCompress::Finish).unwrap();
                let mut inner = Vec::new();
                put_var(&mut inner, p.len() as i32);
                put_var(&mut self.out, (inner.len() + z.len()) as i32);
                self.out.extend_from_slice(&inner);
                self.out.extend_from_slice(&z);
            }
        }
    }
    async fn flush(&mut self) -> std::io::Result<()> {
        if !self.out.is_empty() {
            if let Some(c) = &mut self.enc {
                c.encrypt(&mut self.out);
            }
            self.s.write_all(&self.out).await?;
            self.out.clear();
        }
        Ok(())
    }
    /// Next packet as (id, payload).
    async fn next(&mut self) -> std::io::Result<(i32, Vec<u8>)> {
        loop {
            let avail = &self.buf[self.start..];
            let mut i = 0;
            if let Some(len) = get_var(avail, &mut i) {
                let len = len as usize;
                if avail.len() >= i + len {
                    let frame = avail[i..i + len].to_vec();
                    let wire = (i + len) as u64;
                    self.start += i + len;
                    if self.start > 1 << 20 {
                        self.buf.drain(..self.start);
                        self.start = 0;
                    }
                    self.stats.packets.fetch_add(1, Relaxed);
                    let data = if self.threshold.is_some() {
                        let mut j = 0;
                        let dlen = get_var(&frame, &mut j).unwrap() as usize;
                        if dlen == 0 {
                            frame[j..].to_vec()
                        } else {
                            let mut o = Vec::with_capacity(dlen);
                            self.inflate.reset(true);
                            self.inflate.decompress_vec(&frame[j..], &mut o, FlushDecompress::Finish).map_err(|e| std::io::Error::other(e))?;
                            o
                        }
                    } else {
                        frame
                    };
                    let mut k = 0;
                    let id = get_var(&data, &mut k).unwrap_or(-1);
                    let slot = &self.stats.by_id[(id as usize) & 0xff];
                    slot.0.fetch_add(1, Relaxed);
                    slot.1.fetch_add(wire, Relaxed);
                    if let Some(f) = &mut self.dump {
                        use std::io::Write;
                        f.write_all(&(wire as u32).to_le_bytes())?;
                        f.write_all(&(data.len() as u32).to_le_bytes())?;
                        f.write_all(&data)?;
                    }
                    return Ok((id, data[k..].to_vec()));
                }
            }
            let mut tmp = [0u8; 65536];
            let n = self.s.read(&mut tmp).await?;
            if n == 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "closed"));
            }
            self.stats.bytes.fetch_add(n as u64, Relaxed);
            if let Some(c) = &mut self.dec {
                c.decrypt(&mut tmp[..n]);
            }
            self.buf.extend_from_slice(&tmp[..n]);
        }
    }
}

async fn bot(addr: String, name: String, secs: u64, mode: Mode, session: Option<Arc<str>>, stats: Arc<Stats>) -> std::io::Result<()> {
    let t0 = Instant::now();
    let s = TcpStream::connect(&addr).await?;
    s.set_nodelay(true)?;
    let first = name.trim_start_matches(|c: char| !c.is_ascii_digit()).parse() == Ok(0);
    let dump = std::env::var_os("FLINT_BENCH_DUMP").filter(|_| first).map(std::fs::File::create).transpose()?.map(std::io::BufWriter::new);
    let mut c = Conn { enc: None, dec: None, s, buf: Vec::new(), start: 0, threshold: None, inflate: Decompress::new(true), deflate: Compress::new(Compression::new(1), true), out: Vec::new(), stats: stats.clone(), dump };
    let (host, port) = addr.rsplit_once(':').unwrap();
    let mut b = Vec::new();
    put_var(&mut b, PROTOCOL);
    put_str(&mut b, host);
    b.extend_from_slice(&port.parse::<u16>().unwrap().to_be_bytes());
    put_var(&mut b, 2);
    c.queue(0, &b);
    let mut b = Vec::new();
    put_str(&mut b, &name);
    b.extend_from_slice(&[0u8; 16]);
    c.queue(0, &b);
    c.flush().await?;
    // login (26.4: compression starts after login_acknowledged, in both directions)
    let mut pending = None;
    let mut keys = None;
    loop {
        let (id, d) = c.next().await?;
        match id {
            3 => {
                let mut i = 0;
                let t = get_var(&d, &mut i).unwrap();
                pending = if t >= 0 { Some(t as usize) } else { None };
            }
            2 => {
                c.queue(3, &[]);
                c.flush().await?;
                c.threshold = pending;
                break;
            }
            1 => {
                // The server's half of the key exchange: salt, its name, its public key and
                // whether it asks the session server about the player.
                let salt = i64::from_be_bytes(d[..8].try_into().unwrap());
                let mut i = 8;
                let n = get_var(&d, &mut i).unwrap() as usize;
                let server_name = String::from_utf8_lossy(&d[i..i + n]).into_owned();
                i += n;
                let n = get_var(&d, &mut i).unwrap() as usize;
                let server_public = &d[i..i + n];
                let authenticate = d[i + n] == 1;
                let (public, k) = login::answer(&server_name, server_public, salt, &name, PROTOCOL, authenticate).ok_or_else(|| std::io::Error::other("bad key from the server"))?;
                if authenticate {
                    let Some(session) = &session else {
                        return Err(std::io::Error::other("the server checks accounts: give the session stand-in it asks (tools/fake_services.py)"));
                    };
                    login::allow(session, &name, &k.server_id).await?;
                }
                let mut b = Vec::new();
                put_var(&mut b, public.len() as i32);
                b.extend_from_slice(&public);
                b.extend_from_slice(&k.integrity);
                c.queue(1, &b);
                c.flush().await?;
                keys = Some(k);
            }
            6 => {
                // apply_options: options_applied is the last plain packet each way.
                c.queue(5, &[]);
                c.flush().await?;
                if d.first().is_some_and(|f| f & 1 != 0) {
                    let k = keys.take().ok_or_else(|| std::io::Error::other("encryption without a key exchange"))?;
                    c.enc = Some(Cfb8::new(&k.client_to_server_key, &k.client_to_server_iv));
                    let mut dec = Cfb8::new(&k.server_to_client_key, &k.server_to_client_iv);
                    // Bytes read past the packet are already ciphertext.
                    let rest = c.start;
                    dec.decrypt(&mut c.buf[rest..]);
                    c.dec = Some(dec);
                }
            }
            0 => return Err(std::io::Error::other(format!("login disconnect: {}", String::from_utf8_lossy(&d)))),
            _ => {}
        }
    }
    // configuration
    let mut b = Vec::new();
    put_str(&mut b, "en_us");
    b.push(std::env::var("FLINT_BENCH_VIEW").ok().and_then(|v| v.parse().ok()).unwrap_or(10)); // view distance
    put_var(&mut b, 0);
    b.push(1);
    b.push(0x7f);
    put_var(&mut b, 1);
    b.push(0);
    b.push(1);
    put_var(&mut b, 0);
    c.queue(0, &b);
    c.flush().await?;
    loop {
        let (id, d) = c.next().await?;
        match id {
            0x0f => {
                // select_known_packs: echo
                c.queue(7, &d);
                c.flush().await?;
            }
            4 => {
                c.queue(4, &d);
                c.flush().await?;
            }
            5 => {
                // ping, which every game client answers (Fabric waits for it)
                c.queue(5, &d);
                c.flush().await?;
            }
            9 => {
                // resource_pack_push (a server with plugins): accepted, downloaded, loaded.
                for status in [3, 4, 0] {
                    let mut b = d[..16].to_vec();
                    put_var(&mut b, status);
                    c.queue(6, &b);
                }
                c.flush().await?;
            }
            3 => {
                c.queue(3, &[]);
                c.flush().await?;
                break;
            }
            2 => return Err(std::io::Error::other("config disconnect")),
            _ => {}
        }
    }
    // play
    let (mut x, mut y, mut z) = (0.5f64, -60.0f64, 0.5f64);
    let mut spawned = false;
    let end = Instant::now() + Duration::from_secs(secs);
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let mut angle = fastrand::f64() * std::f64::consts::TAU;
    let (ox, oz) = (fastrand::f64() * 32.0 - 16.0, fastrand::f64() * 32.0 - 16.0);
    let (mut cx, mut cz) = (ox, oz);
    // (BENCH_WAY: by its name and this number instead, so that two runs see the same land.)
    let way = std::env::var("BENCH_WAY").ok().map(|n| name.bytes().chain(n.bytes()).fold(7, |h, b| h * 31 % 1_000_003 + b as u64));
    let dir = way.map_or_else(fastrand::f64, |w| fastrand::Rng::with_seed(w).f64()) * std::f64::consts::TAU;
    // Height the bot climbs to before it moves sideways (hover and fly modes).
    let mut climb_to: Option<f64> = None;
    // Where somebody at home goes next, and how many ticks they rest once they are there.
    let mut ways = fastrand::Rng::with_seed(name.bytes().fold(7, |h, b| h * 31 % 1_000_003 + b as u64));
    let (mut goal, mut rest) = ((0.0, 0.0), 0u32);
    // Builders: how often they have clicked, and their ticks at the plot.
    let (mut clicks, mut waited) = (0usize, 0u32);
    // A jump: how far above the ground, and how fast it goes up.
    let (mut above, mut rise) = (0.0, 0.0);
    let mut my_chunks = 0u64;
    let mut acks: Vec<Vec<u8>> = Vec::new();
    // Stand still until the first chunk batch has arrived (or 3 s have passed): vanilla
    // rejects a move that arrives before the player's first server tick ("moved too
    // quickly"), and a real client is still loading then anyway.
    let mut move_from = Instant::now();
    let mut batch_seen = false;
    let mut mixes = Mixes::new(&name);
    loop {
        tokio::select! {
            r = c.next() => {
                let (id, d) = r?;
                mixes.came(id);
                match id {
                    46 => { c.queue(28, &d); }
                    63 => { c.queue(45, &d); } // ping, which every game client answers
                    47 => {
                        stats.chunks.fetch_add(1, Relaxed);
                        my_chunks += 1;
                        if my_chunks == 1 {
                            stats.first_chunk_ms.lock().unwrap().push(t0.elapsed().as_millis() as u64);
                        }
                        if my_chunks == VIEW_CHUNKS {
                            stats.view_ms.lock().unwrap().push(t0.elapsed().as_millis() as u64);
                        }
                    }
                    12 => {
                        c.queue(11, &25.0f32.to_be_bytes());
                        if spawned && !batch_seen {
                            batch_seen = true;
                            move_from = move_from.min(Instant::now() + Duration::from_millis(300));
                        }
                    }
                    74 => {
                        let mut i = 0;
                        let tid = get_var(&d, &mut i).unwrap();
                        let f = |o: usize| f64::from_be_bytes(d[i + o..i + o + 8].try_into().unwrap());
                        x = f(0); y = f(8); z = f(16);
                        let mut b = Vec::new();
                        put_var(&mut b, tid);
                        for v in [x, y, z] { b.extend_from_slice(&v.to_be_bytes()); }
                        b.extend_from_slice(&0f32.to_be_bytes());
                        b.extend_from_slice(&0f32.to_be_bytes());
                        // Accepted on the bot's next tick, as a game client does on its next
                        // frame. Vanilla 26.4 treats the accept as a move and rejects it (with a
                        // new teleport) until the player's first server tick, so an instant
                        // answer ping-pongs with a busy server as fast as the socket allows.
                        acks.push(b);
                        if !spawned {
                            spawned = true;
                            move_from = Instant::now() + Duration::from_secs(3);
                            c.queue(44, &[]);
                            stats.joined.fetch_add(1, Relaxed);
                            stats.join_ms.lock().unwrap().push(t0.elapsed().as_millis() as u64);
                            if std::env::var_os("FLINT_BENCH_DEBUG").is_some() {
                                eprintln!("{name} spawned at {x:.1} {y:.1} {z:.1}");
                            }
                            // Circles are centred near where the server put the bot.
                            cx = x + ox;
                            cz = z + oz;
                            climb_to = match mode {
                                Mode::Hover(h) => Some(y + h),
                                Mode::Home(_) => {
                                    (cx, cz) = (x, z);
                                    goal = (x, z);
                                    Some(y + 30.0)
                                }
                                Mode::Fly(top, _) => Some(top),
                                Mode::Build => Some(y + 2.0),
                                _ => None,
                            };
                            if let Mode::Build = mode {
                                // Plots of 8 by 8 blocks, 12 in a row.
                                let i: i64 = name.rsplit(|c: char| !c.is_ascii_digit()).next().unwrap_or("").parse().unwrap_or(0);
                                (cx, cz) = ((i % 12 * 8 - 44) as f64 + 0.5, (i / 12 * 8 - 28) as f64 + 0.5);
                                let mut b = 36i16.to_be_bytes().to_vec();
                                b.extend_from_slice(&[64, 1, 0, 0]); // 64 stone, nothing special about them
                                c.queue(57, &b); // set_creative_mode_slot
                            }
                        } else {
                            stats.corrections.fetch_add(1, Relaxed);
                            if std::env::var_os("FLINT_BENCH_DEBUG").is_some() {
                                eprintln!("{name} was moved to {x:.1} {y:.1} {z:.1}");
                            }
                        }
                    }
                    33 => return Err(std::io::Error::other("kicked")),
                    _ => {}
                }
                c.flush().await?;
            }
            _ = tick.tick() => {
                if Instant::now() > end { return Ok(()); }
                for b in acks.drain(..) {
                    c.queue(0, &b);
                }
                c.flush().await?;
                if spawned && Instant::now() >= move_from {
                    let climbing = climb_to.is_some_and(|top| y < top);
                    if climbing {
                        y = (y + 0.5).min(climb_to.unwrap()); // straight up at 10 blocks/s
                    } else {
                        match mode {
                            Mode::Explore => {
                                x += dir.cos() * 0.5; // 10 blocks/s in a straight line
                                z += dir.sin() * 0.5;
                            }
                            Mode::Fly(_, speed) => {
                                x += dir.cos() * speed / 20.0;
                                z += dir.sin() * speed / 20.0;
                            }
                            Mode::Home(r) => {
                                let (dx, dz) = (goal.0 - x, goal.1 - z);
                                let d = dx.hypot(dz);
                                if rest > 0 {
                                    rest -= 1;
                                } else if d < 0.01 {
                                    goal = (cx + (ways.f64() * 2.0 - 1.0) * r, cz + (ways.f64() * 2.0 - 1.0) * r);
                                    rest = ways.u32(0..100);
                                } else {
                                    let step = d.min(4.317 / 20.0); // as fast as a player walks
                                    x += dx / d * step;
                                    z += dz / d * step;
                                }
                            }
                            Mode::Build => {
                                let d = (cx - x).hypot(cz - z);
                                if d > 0.01 {
                                    x += (cx - x) / d * d.min(0.4);
                                    z += (cz - z) / d * d.min(0.4);
                                } else {
                                    waited += 1;
                                    if waited % 2 == 0 {
                                        let (dx, dz) = RING[clicks % 8];
                                        let (bx, by, bz) = (cx.floor() as i64 + dx, y.floor() as i64 - 2, cz.floor() as i64 + dz);
                                        let mut b = Vec::new();
                                        put_var(&mut b, 0); // the main hand; or: start to dig
                                        if clicks % 16 < 8 {
                                            b.extend_from_slice(&block_pos(bx, by - 1, bz));
                                            put_var(&mut b, 1); // the top of the ground
                                            for v in [0.5f32, 1.0, 0.5] { b.extend_from_slice(&v.to_be_bytes()); }
                                            b.extend_from_slice(&[0, 0]);
                                            put_var(&mut b, clicks as i32 + 1);
                                            c.queue(66, &b); // use_item_on
                                        } else {
                                            b.extend_from_slice(&block_pos(bx, by, bz));
                                            b.push(1);
                                            put_var(&mut b, clicks as i32 + 1);
                                            c.queue(41, &b); // player_action
                                        }
                                        clicks += 1;
                                    }
                                }
                            }
                            Mode::Walk | Mode::Run | Mode::Hover(_) => {
                                // Walk to the circle first (also after the server moved the bot
                                // back), so no single step is longer than a player's.
                                let (dx, dz) = (cx + angle.cos() * 6.0 - x, cz + angle.sin() * 6.0 - z);
                                let d = dx.hypot(dz);
                                if d > 0.45 {
                                    x += dx / d * 0.4;
                                    z += dz / d * 0.4;
                                } else {
                                    angle += 0.05;
                                    x = cx + angle.cos() * 6.0;
                                    z = cz + angle.sin() * 6.0;
                                }
                            }
                        }
                    }
                    if let Mode::Run = mode {
                        // Up with a jump and down again, tick by tick as the game moves a player.
                        if above == 0.0 {
                            rise = 0.42;
                        }
                        above = f64::max(above + rise, 0.0);
                        rise = (rise - 0.08) * 0.98;
                    }
                    let mut b = Vec::new();
                    for v in [x, y + above, z] { b.extend_from_slice(&v.to_be_bytes()); }
                    b.extend_from_slice(&((angle.to_degrees() as f32) % 360.0).to_be_bytes());
                    b.extend_from_slice(&0f32.to_be_bytes());
                    b.push(if climb_to.is_some() || above > 0.0 { 0 } else { 1 }); // on the ground unless flying or jumping
                    c.queue(31, &b);
                    c.queue(13, &[]); // client_tick_end
                    c.flush().await?;
                }
            }
        }
    }
}

#[tokio::main]
async fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 4 {
        eprintln!("usage: flint-bench <host:port> <bots> <seconds> [walk|run|explore|hover[:H]|home[:R]|fly[:Y[:SPEED]]|build] [join_interval_ms] [name_prefix] [session host:port]");
        std::process::exit(2);
    }
    let addr = a[1].clone();
    let n: usize = a[2].parse().unwrap();
    let secs: u64 = a[3].parse().unwrap();
    let Some(mode) = a.get(4).map(|s| parse_mode(s)).unwrap_or(Some(Mode::Walk)) else {
        eprintln!("unknown mode {}", a[4]);
        std::process::exit(2);
    };
    let interval: u64 = a.get(5).and_then(|s| s.parse().ok()).unwrap_or(50);
    let prefix = a.get(6).cloned().unwrap_or_else(|| "bot".into());
    // An online mode server's stand-in for Mojang's session server (tools/fake_services.py).
    let session: Option<Arc<str>> = a.get(7).map(|s| s.as_str().into());
    let stats = Arc::new(Stats::default());
    let started = Instant::now();
    let mut handles = Vec::new();
    for i in 0..n {
        let (addr, stats, session, name) = (addr.clone(), stats.clone(), session.clone(), format!("{prefix}{i}"));
        let stay = secs.saturating_sub((i as u64 * interval) / 1000);
        handles.push(tokio::spawn(async move {
            if let Err(e) = bot(addr, name.clone(), stay, mode, session, stats.clone()).await {
                stats.failed.fetch_add(1, Relaxed);
                eprintln!("{name}: {e}");
            }
        }));
        tokio::time::sleep(Duration::from_millis(interval)).await;
    }
    // Chunks received in the last 30 s of the run (the second half of a shorter one), when
    // every bot is online and past its first view: the rate the server keeps up while the
    // bots move.
    let late = secs.saturating_sub(30).max(secs / 2);
    let mark = if late >= 2 {
        tokio::time::sleep_until((started + Duration::from_secs(late)).into()).await;
        Some((stats.chunks.load(Relaxed), Instant::now()))
    } else {
        None
    };
    for h in handles {
        let _ = h.await;
    }
    let late_rate = mark.map(|(c, t)| (stats.chunks.load(Relaxed) - c) as f64 / t.elapsed().as_secs_f64()).unwrap_or(0.0);
    let mut j = stats.join_ms.lock().unwrap().clone();
    j.sort();
    let pct = |p: f64| if j.is_empty() { 0 } else { j[((j.len() - 1) as f64 * p) as usize] };
    let sorted = |m: &std::sync::Mutex<Vec<u64>>| {
        let mut v = m.lock().unwrap().clone();
        v.sort();
        v
    };
    let of = |v: &[u64], p: f64| if v.is_empty() { 0 } else { v[((v.len() - 1) as f64 * p) as usize] };
    let (first, view) = (sorted(&stats.first_chunk_ms), sorted(&stats.view_ms));
    // Top packet ids by wire bytes: [id, packets, bytes].
    let mut ids: Vec<(usize, u64, u64)> = stats.by_id.iter().enumerate().map(|(i, (p, b))| (i, p.load(Relaxed), b.load(Relaxed))).filter(|t| t.2 > 0).collect();
    ids.sort_by_key(|t| std::cmp::Reverse(t.2));
    let top: Vec<String> = ids.iter().take(30).map(|(i, p, b)| format!("[{i},{p},{b}]")).collect();
    println!(
        "{{\"bots\":{n},\"joined\":{},\"failed\":{},\"join_ms_p50\":{},\"join_ms_p95\":{},\"first_chunk_ms_p50\":{},\"first_chunk_ms_max\":{},\"view_bots\":{},\"view_ms_min\":{},\"view_ms_p50\":{},\"view_ms_p95\":{},\"corrections\":{},\"rx_mb\":{:.1},\"packets\":{},\"chunks\":{},\"chunks_per_s_late\":{late_rate:.1},\"elapsed_s\":{:.1},\"top_ids\":[{}]}}",
        stats.joined.load(Relaxed),
        stats.failed.load(Relaxed),
        pct(0.5),
        pct(0.95),
        of(&first, 0.5),
        of(&first, 1.0),
        view.len(),
        of(&view, 0.0),
        of(&view, 0.5),
        of(&view, 0.95),
        stats.corrections.load(Relaxed),
        stats.bytes.load(Relaxed) as f64 / 1e6,
        stats.packets.load(Relaxed),
        stats.chunks.load(Relaxed),
        started.elapsed().as_secs_f64(),
        top.join(",")
    );
}
