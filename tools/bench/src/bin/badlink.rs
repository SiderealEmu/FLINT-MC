//! badlink: a bad internet connection between two network namespaces of this machine, for
//! measuring how a server does on one. (Linux has this as `netem`, but many cloud machines
//! come without that kernel module; this needs /dev/net/tun and root only.)
//!
//! usage: badlink <namespace a> <namespace b> <stats file> [key=value ...]
//!
//! a gets the address 10.9.0.1, b 10.9.0.2. Everything a sends b goes "down", the rest "up":
//!   down=KBIT up=KBIT   what the line carries (0: any amount)
//!   delay=MS            one way, each direction
//!   jitter=MS           up to this much more, packets stay in order
//!   loss=PERCENT        of the packets of both directions, at random
//!   burst=N             losses come in groups of N packets on average (default 1)
//!   queue=MS            how long the line's buffer is; what finds it full is dropped
//!   seed=N
//!
//! Prints "ready", then runs until it is killed. The stats file has one JSON object, written
//! again twice a second: packets and bytes offered and dropped each way.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
struct Line {
    kbit: f64,
    delay: Duration,
    jitter: Duration,
    loss: f64,
    burst: f64,
    queue: Duration,
}

#[derive(Default)]
struct Count {
    packets: AtomicU64,
    bytes: AtomicU64,
    lost: AtomicU64,
    full: AtomicU64,
}

fn tun(name: &str, ns: &str, addr: &str, peer: &str) -> File {
    #[repr(C)]
    struct IfReq {
        name: [u8; 16],
        flags: i16,
        pad: [u8; 22],
    }
    let mut req = IfReq { name: [0; 16], flags: (libc::IFF_TUN | libc::IFF_NO_PI) as i16, pad: [0; 22] };
    req.name[..name.len()].copy_from_slice(name.as_bytes());
    let fd = unsafe { libc::open(c"/dev/net/tun".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC) };
    assert!(fd >= 0, "cannot open /dev/net/tun: {}", std::io::Error::last_os_error());
    let r = unsafe { libc::ioctl(fd, libc::TUNSETIFF as _, &mut req) };
    assert!(r >= 0, "cannot make {name}: {}", std::io::Error::last_os_error());
    let ip = |args: &str| {
        let ok = Command::new("ip").args(args.split(' ')).status().is_ok_and(|s| s.success());
        assert!(ok, "ip {args} failed");
    };
    ip(&format!("link set {name} netns {ns}"));
    ip(&format!("-n {ns} addr add {addr} peer {peer} dev {name}"));
    ip(&format!("-n {ns} link set {name} mtu 1500 txqueuelen 1000 up"));
    ip(&format!("-n {ns} link set lo up"));
    unsafe { File::from_raw_fd(fd) }
}

/// Carries what `from` sends to `to`.
fn carry(mut from: File, mut to: File, line: Line, seed: u64, count: Arc<Count>) {
    let (tx, rx) = mpsc::channel::<(Instant, Vec<u8>)>();
    std::thread::spawn(move || {
        for (at, packet) in rx {
            let now = Instant::now();
            if at > now {
                std::thread::sleep(at - now);
            }
            let _ = to.write_all(&packet);
        }
    });
    let mut rng = fastrand::Rng::with_seed(seed);
    let mut buf = [0u8; 2048];
    // When the line has sent all it was given, and when the last packet arrives.
    let (mut free, mut last) = (Instant::now(), Instant::now());
    let mut losing = false;
    loop {
        let Ok(n) = from.read(&mut buf) else { return };
        let now = Instant::now();
        count.packets.fetch_add(1, Relaxed);
        count.bytes.fetch_add(n as u64, Relaxed);
        // Two states (Gilbert): a loss goes on with 1 - 1/burst, and starts so often that
        // `loss` of all packets are gone.
        let p = if losing { 1.0 - 1.0 / line.burst } else { (line.loss / line.burst / (1.0 - line.loss)).min(1.0) };
        losing = rng.f64() < p;
        if losing {
            count.lost.fetch_add(1, Relaxed);
            continue;
        }
        free = free.max(now);
        if free - now > line.queue {
            count.full.fetch_add(1, Relaxed);
            continue;
        }
        if line.kbit > 0.0 {
            free += Duration::from_secs_f64(n as f64 * 8.0 / (line.kbit * 1000.0));
        }
        last = last.max(free + line.delay + line.jitter.mul_f64(rng.f64()));
        if tx.send((last, buf[..n].to_vec())).is_err() {
            return;
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, a, b, stats, rest @ ..] = &args[..] else {
        eprintln!("usage: badlink <namespace a> <namespace b> <stats file> [key=value ...]");
        std::process::exit(2);
    };
    let get = |k: &str, d: f64| rest.iter().find_map(|s| s.strip_prefix(k)?.strip_prefix('=')).map_or(d, |v| v.parse().expect("a number"));
    let ms = |k: &str, d: f64| Duration::from_secs_f64(get(k, d) / 1000.0);
    let line = |kbit| Line { kbit, delay: ms("delay", 0.0), jitter: ms("jitter", 0.0), loss: get("loss", 0.0) / 100.0, burst: get("burst", 1.0).max(1.0), queue: ms("queue", 200.0) };
    let (down, up) = (line(get("down", 0.0)), line(get("up", 0.0)));
    let (fa, fb) = (tun("bada", a, "10.9.0.1", "10.9.0.2"), tun("badb", b, "10.9.0.2", "10.9.0.1"));
    let (cd, cu) = (Arc::new(Count::default()), Arc::new(Count::default()));
    let seed = get("seed", 1.0) as u64;
    for (from, to, l, s, c) in [(&fa, &fb, down, seed, &cd), (&fb, &fa, up, seed + 1000, &cu)] {
        let (from, to, c) = (from.try_clone().unwrap(), to.try_clone().unwrap(), c.clone());
        std::thread::spawn(move || carry(from, to, l, s, c));
    }
    println!("ready");
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let one = |c: &Count| format!(r#"{{"packets":{},"bytes":{},"lost":{},"full":{}}}"#, c.packets.load(Relaxed), c.bytes.load(Relaxed), c.lost.load(Relaxed), c.full.load(Relaxed));
        let _ = std::fs::write(stats, format!(r#"{{"down":{},"up":{}}}"#, one(&cd), one(&cu)));
    }
}
