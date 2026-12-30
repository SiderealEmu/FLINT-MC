//! The network, for plugins: web requests, and only to hosts the server's owner listed
//! for the plugin (`[plugins.network]` in flint.toml). The same rules say where web sockets
//! (`sockets`) and TCP lines (`tcp`) go, and on which ports a plugin may listen.
//!
//! A request is checked and numbered on the game thread, travels on a thread of its own,
//! and its answer waits in a channel until the plugin clock hands it to the plugin: the
//! game never waits for the network.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;
use ureq::RequestExt;
use ureq::config::Config;
use ureq::http;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

/// The biggest body a plugin may send, and the biggest answer it may get.
pub const BODY_MAX: usize = 1 << 20;
pub const ANSWER_MAX: usize = 4 << 20;
/// Requests one plugin may have under way.
pub const IN_FLIGHT_MAX: u32 = 8;
const TIMEOUT_DEFAULT_MS: u32 = 10_000;
const TIMEOUT_MAX_MS: u32 = 60_000;
const URL_MAX: usize = 8 << 10;
const HEADERS_MAX: usize = 64;
const HEADER_MAX: usize = 8 << 10;
/// Headers the server sets itself: a plugin naming another `Host` could reach a site
/// the owner never listed on the same address.
const OWN_HEADERS: &[&str] =
    &["host", "content-length", "transfer-encoding", "connection", "upgrade", "proxy-authorization", "proxy-connection", "te", "trailer"];

#[derive(Clone, Debug, PartialEq)]
enum HostPat {
    /// `*`: any host.
    Any,
    /// `*.example.org`: the hosts under it (kept as `.example.org`).
    Under(String),
    Exactly(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PortPat {
    /// No port given: the scheme's own (80 for http, 443 for https).
    Usual,
    Any,
    One(u16),
}

#[derive(Clone, Debug, PartialEq)]
struct Rule {
    host: HostPat,
    port: PortPat,
}

/// How a host came to be allowed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trust {
    /// The owner wrote this very host: whatever address it has is meant, a machine on
    /// the local network included.
    Named,
    /// It matched a `*` pattern: only addresses out on the internet count, so a wide
    /// pattern never opens the owner's own network (or a name that points into it).
    Wide,
}

/// Which hosts each plugin may reach. Empty: none, for anyone.
#[derive(Clone, Debug, Default)]
pub struct Policy {
    /// By plugin id; `*` holds the rules for every plugin.
    rules: BTreeMap<String, Vec<Rule>>,
    /// Where each may listen for callers (`"listen 8192"`).
    listens: BTreeMap<String, Vec<SocketAddr>>,
}

impl Policy {
    /// From flint.toml: plugin id (or `*`) to the hosts it may reach. Entries that make
    /// no sense are logged and left out.
    pub fn parse(table: &BTreeMap<String, Vec<String>>) -> Policy {
        let (mut rules, mut listens) = (BTreeMap::new(), BTreeMap::new());
        for (plugin, hosts) in table {
            let mut list = Vec::new();
            for h in hosts {
                if let Some(at) = h.trim().strip_prefix("listen ") {
                    match port_to_listen_on(at) {
                        Ok(at) => listens.entry(plugin.clone()).or_insert_with(Vec::new).push(at),
                        Err(e) => log::warn!("[plugins.network] {plugin}: \"{h}\" is nothing to listen on ({e})"),
                    }
                    continue;
                }
                match rule(h) {
                    Ok(r) => list.push(r),
                    Err(e) => log::warn!("[plugins.network] {plugin}: \"{h}\" is not a host this can allow ({e})"),
                }
            }
            if !list.is_empty() {
                rules.insert(plugin.clone(), list);
            }
        }
        Policy { rules, listens }
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.listens.is_empty()
    }

    /// The plugins with rules, for the log.
    pub fn plugins(&self) -> Vec<&str> {
        self.rules.keys().chain(self.listens.keys().filter(|p| !self.rules.contains_key(*p))).map(String::as_str).collect()
    }

    /// Whether `plugin` may reach `host` on `port` (`usual`: the scheme's own port).
    pub fn allows(&self, plugin: &str, host: &str, port: u16, usual: u16) -> Option<Trust> {
        let host = norm(host);
        let mut found = None;
        for key in [plugin, "*"] {
            for r in self.rules.get(key).into_iter().flatten() {
                let port_ok = match r.port {
                    PortPat::Usual => port == usual,
                    PortPat::Any => true,
                    PortPat::One(p) => p == port,
                };
                if !port_ok {
                    continue;
                }
                match &r.host {
                    HostPat::Exactly(h) if *h == host => return Some(Trust::Named),
                    HostPat::Under(tail) if host.len() > tail.len() && host.ends_with(tail.as_str()) => found = Some(Trust::Wide),
                    HostPat::Any => found = Some(Trust::Wide),
                    _ => {}
                }
            }
        }
        found
    }

    /// The hosts written for a plugin, for messages.
    fn has_rules_for(&self, plugin: &str) -> bool {
        self.rules.contains_key(plugin) || self.rules.contains_key("*")
    }
}

/// A host the way rules and addresses are compared: lowercase, no brackets around an
/// IPv6 address, no trailing dot, addresses in one spelling.
fn norm(host: &str) -> String {
    let h = host.trim().trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').to_ascii_lowercase();
    match h.parse::<IpAddr>() {
        Ok(ip) => ip.to_string(),
        Err(_) => h,
    }
}

/// What follows `listen `: a port, or one of this machine's addresses with a port.
fn port_to_listen_on(text: &str) -> Result<SocketAddr, String> {
    let t = text.trim();
    let at = match t.parse::<u16>() {
        Ok(port) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
        Err(_) => t.parse().map_err(|_| "write a port, or an address and a port: listen 8192, listen 127.0.0.1:8192")?,
    };
    if at.port() == 0 { Err("port 0 is none".into()) } else { Ok(at) }
}

/// One entry of a plugin's list: `host`, `host:port`, `host:*`, `*.domain`, `*`.
fn rule(text: &str) -> Result<Rule, String> {
    let t = text.trim();
    if t.is_empty() {
        return Err("it is empty".into());
    }
    if t.contains("://") || t.contains('/') {
        return Err("write the host only, without http:// or a path".into());
    }
    // An IPv6 address has colons of its own: with a port it is written [::1]:8080.
    let (host, port) = if let Some(rest) = t.strip_prefix('[') {
        let (h, after) = rest.split_once(']').ok_or("the [ has no ]")?;
        (h, after.strip_prefix(':'))
    } else if t.matches(':').count() == 1 {
        let (h, p) = t.split_once(':').unwrap();
        (h, Some(p))
    } else {
        (t, None)
    };
    let port = match port {
        None => PortPat::Usual,
        Some("*") => PortPat::Any,
        Some(p) => PortPat::One(p.parse().map_err(|_| format!("\"{p}\" is not a port"))?),
    };
    let host = if host == "*" {
        HostPat::Any
    } else if let Some(tail) = host.strip_prefix("*.") {
        if tail.is_empty() || tail.contains('*') {
            return Err("a * stands for the front of a name only, as in *.example.org".into());
        }
        HostPat::Under(format!(".{}", norm(tail)))
    } else if host.contains('*') {
        return Err("a * stands for the front of a name only, as in *.example.org".into());
    } else {
        HostPat::Exactly(norm(host))
    };
    if let HostPat::Under(h) | HostPat::Exactly(h) = &host
        && (h.is_empty() || !h.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':' | '_')))
    {
        return Err("a host is letters, digits, dots and dashes".into());
    }
    Ok(Rule { host, port })
}

/// An address out on the internet: not this machine, not the local network, not an
/// address with a special meaning (a cloud's metadata service is link-local).
pub fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return public_v4(v4);
            }
            let s = v6.segments();
            let carried = |at: usize| public_v4(Ipv4Addr::from((s[at] as u32) << 16 | s[at + 1] as u32));
            // 64:ff9b::/96 carries an IPv4 address in its last 32 bits (NAT64), ::/96 did so once.
            if (s[0] == 0x64 && s[1] == 0xff9b || s[0] == 0 && s[1] == 0) && s[2..6] == [0, 0, 0, 0] {
                return carried(6);
            }
            // 2002::/16 carries it behind these 16 bits (6to4).
            if s[0] == 0x2002 {
                return carried(1);
            }
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || s[0] & 0xfe00 == 0xfc00 // unique local
                || s[0] & 0xffc0 == 0xfe80 // link-local
                || s[0] & 0xffc0 == 0xfec0 // site-local, as it was called
                || (s[0] == 0x64 && s[1] == 0xff9b && s[2] == 1) // a network's own NAT64
                || (s[0] == 0x2001 && s[1] == 0) // Teredo: whoever is behind some IPv4 address
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || v6 == Ipv6Addr::LOCALHOST)
        }
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || o[0] == 0
        || (o[0] == 100 && o[1] & 0xc0 == 64) // shared address space (carrier NAT)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // protocol assignments
        || (o[0] == 198 && o[1] & 0xfe == 18) // benchmarking
        || o[0] >= 240)
}

/// A request that passed the checks, ready to travel.
pub struct Job {
    pub number: u32,
    method: http::Method,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    timeout: Duration,
}

/// What came back.
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// A finished request, waiting for the plugin clock.
pub struct Done {
    pub number: u32,
    pub result: Result<Answer, String>,
}

/// The parts of an address the rules look at: host, port, and the scheme's own port.
/// `[plain, secure]`: the schemes there are.
fn target(url: &str, schemes: [&str; 2]) -> Result<(String, u16, u16), String> {
    if url.len() > URL_MAX {
        return Err("the address is too long".into());
    }
    let uri: http::Uri = url.parse().map_err(|e| format!("\"{url}\" is not an address: {e}"))?;
    let usual = match uri.scheme_str() {
        Some(s) if s == schemes[0] => 80,
        Some(s) if s == schemes[1] => 443,
        _ => return Err(format!("an address starts with {}:// or {}://", schemes[0], schemes[1])),
    };
    let authority = uri.authority().ok_or("the address names no host")?;
    if authority.as_str().contains('@') {
        return Err("an address with a user name in it is not accepted: send an Authorization header".into());
    }
    let host = authority.host();
    if host.is_empty() {
        return Err("the address names no host".into());
    }
    Ok((host.to_string(), authority.port_u16().unwrap_or(usual), usual))
}

const WEB: [&str; 2] = ["http", "https"];
const SOCKET: [&str; 2] = ["ws", "wss"];

/// Whether `plugin` may send a request to this address, or open a socket to it.
pub fn allowed(policy: &Policy, plugin: &str, url: &str) -> bool {
    // (A TCP line: the port is always said.)
    if let Some(to) = url.strip_prefix("tcp://") {
        let port = to.rsplit_once(':').and_then(|(host, port)| Some((host, port.parse().ok()?)));
        return port.is_some_and(|(host, port)| port != 0 && policy.allows(plugin, host, port, 0).is_some());
    }
    let to = target(url, WEB).or_else(|_| target(url, SOCKET));
    to.is_ok_and(|(host, port, usual)| policy.allows(plugin, &host, port, usual).is_some())
}

/// Where a web socket goes, once the rules allow it.
pub struct SocketTarget {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub trust: Trust,
}

pub fn socket_target(policy: &Policy, plugin: &str, url: &str) -> Result<SocketTarget, String> {
    let (host, port, usual) = target(url, SOCKET)?;
    let trust = may_reach(policy, plugin, &host, port, usual)?;
    Ok(SocketTarget { host: norm(&host), port, tls: usual == 443, trust })
}

/// Where a TCP line goes, once the rules allow it. The entry has to say the port: a host alone
/// is for the web.
pub fn line_target(policy: &Policy, plugin: &str, host: &str, port: u16, tls: bool) -> Result<SocketTarget, String> {
    let host = norm(host);
    if host.is_empty() || port == 0 {
        return Err("that is no host and port".into());
    }
    if !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':' | '_')) {
        return Err(format!("\"{host}\" is not a host"));
    }
    let trust = may_reach(policy, plugin, &host, port, 0)?;
    Ok(SocketTarget { host, port, tls, trust })
}

/// The address a plugin may listen on for this port, or why it may not.
pub fn may_listen(policy: &Policy, plugin: &str, port: u16) -> Result<SocketAddr, String> {
    let found = [plugin, "*"].iter().filter_map(|key| policy.listens.get(*key)).flatten().find(|at| at.port() == port);
    found.copied().ok_or_else(|| {
        if policy.listens.contains_key(plugin) {
            format!("the server's owner has not allowed plugin {plugin} to listen on port {port} (flint.toml, [plugins.network])")
        } else {
            format!("plugins listen on no port of this server; its owner can allow it: flint.toml, [plugins.network], {plugin} = [\"listen {port}\"]")
        }
    })
}

/// The rules on one host, or why the plugin may not reach it.
fn may_reach(policy: &Policy, plugin: &str, host: &str, port: u16, usual: u16) -> Result<Trust, String> {
    policy.allows(plugin, host, port, usual).ok_or_else(|| {
        let shown = match (port == usual, host.contains(':')) {
            (true, _) => host.to_string(),
            (_, true) => format!("[{}]:{port}", norm(host)),
            _ => format!("{host}:{port}"),
        };
        if policy.has_rules_for(plugin) {
            format!("the server's owner has not allowed plugin {plugin} to reach {shown} (flint.toml, [plugins.network])")
        } else {
            format!("plugins have no network access on this server; its owner can allow it: flint.toml, [plugins.network], {plugin} = [\"{shown}\"]")
        }
    })
}

/// Headers a plugin may send along.
pub fn check_headers(headers: &[(String, String)]) -> Result<(), String> {
    if headers.len() > HEADERS_MAX {
        return Err(format!("more than {HEADERS_MAX} headers"));
    }
    for (k, v) in headers {
        if k.len() + v.len() > HEADER_MAX {
            return Err(format!("the header {k} is too long"));
        }
        let name = k.to_ascii_lowercase();
        if OWN_HEADERS.contains(&name.as_str()) || matches!(name.as_str(), "sec-websocket-key" | "sec-websocket-version" | "sec-websocket-extensions") {
            return Err(format!("the header {k} is the server's to set"));
        }
        if http::HeaderName::from_bytes(k.as_bytes()).is_err() || http::HeaderValue::from_str(v).is_err() {
            return Err(format!("the header {k} is not a valid header"));
        }
    }
    Ok(())
}

/// Check a plugin's request against the rules and the limits.
pub fn prepare(
    policy: &Policy,
    plugin: &str,
    number: u32,
    method: &str,
    url: &str,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    timeout_ms: Option<u32>,
) -> Result<Job, String> {
    let method = match method.to_ascii_uppercase().as_str() {
        "GET" => http::Method::GET,
        "POST" => http::Method::POST,
        "PUT" => http::Method::PUT,
        "PATCH" => http::Method::PATCH,
        "DELETE" => http::Method::DELETE,
        "HEAD" => http::Method::HEAD,
        _ => return Err(format!("\"{method}\" is not a method this sends (GET, POST, PUT, PATCH, DELETE, HEAD)")),
    };
    let (host, port, usual) = target(url, WEB)?;
    may_reach(policy, plugin, &host, port, usual)?;
    if matches!(method, http::Method::GET | http::Method::HEAD) && body.is_some() {
        return Err(format!("a {method} request carries no body"));
    }
    if body.as_ref().is_some_and(|b| b.len() > BODY_MAX) {
        return Err(format!("the body is bigger than {} MiB", BODY_MAX >> 20));
    }
    check_headers(&headers)?;
    let timeout = Duration::from_millis(timeout_ms.unwrap_or(TIMEOUT_DEFAULT_MS).clamp(100, TIMEOUT_MAX_MS) as u64);
    Ok(Job { number, method, url: url.to_string(), headers, body, timeout })
}

/// Looks names up like any client, then drops what a plugin was not allowed to reach.
/// The connection goes to an address this returned, so a name cannot answer with a
/// public address for the check and a private one for the connection.
struct Guard {
    policy: Arc<Policy>,
    plugin: String,
    inner: DefaultResolver,
}

impl std::fmt::Debug for Guard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Guard({})", self.plugin)
    }
}

impl Resolver for Guard {
    fn resolve(&self, uri: &http::Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addrs = self.inner.resolve(uri, config, timeout)?;
        let usual = if uri.scheme_str() == Some("http") { 80 } else { 443 };
        let host = uri.host().unwrap_or_default();
        match self.policy.allows(&self.plugin, host, uri.port_u16().unwrap_or(usual), usual) {
            Some(Trust::Named) => Ok(addrs),
            Some(Trust::Wide) => {
                let mut out = self.empty();
                for a in addrs.iter().filter(|a| public(a.ip())) {
                    out.push(*a);
                }
                if out.is_empty() {
                    let why = format!("{host} is an address on a private network; the owner can allow it by writing that very host in [plugins.network]");
                    return Err(ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, why)));
                }
                Ok(out)
            }
            // Not the plugin's host: the proxy the server's environment names, which the
            // request goes through. Its address is the owner's choice.
            None if config.proxy().is_some() => Ok(addrs),
            None => Err(ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("{host} is not allowed for this plugin")))),
        }
    }
}

/// The client a plugin's requests go through: no redirects (each address is checked
/// when the plugin asks for it), an error status is an answer like any other, and
/// connections to a host are kept for the next request.
pub fn agent(policy: Arc<Policy>, plugin: &str) -> ureq::Agent {
    #[allow(deprecated)] // ring has no post-quantum key exchange; fine for these requests
    let _ = rustls::crypto::ring::default_provider().install_default();
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent(format!("Flint-plugin/{plugin}"))
        .timeout_global(Some(Duration::from_millis(TIMEOUT_DEFAULT_MS as u64)))
        .max_idle_connections(IN_FLIGHT_MAX as usize)
        .max_idle_connections_per_host(2)
        .max_idle_age(Duration::from_secs(30))
        .build();
    ureq::Agent::with_parts(config, DefaultConnector::new(), Guard { policy, plugin: plugin.to_string(), inner: DefaultResolver::default() })
}

/// Send a checked request on a thread of its own; the answer goes into `done`.
pub fn send(agent: ureq::Agent, job: Job, done: Sender<Done>) -> Result<(), String> {
    std::thread::Builder::new()
        .name("flint-plugin-http".into())
        .spawn(move || {
            let number = job.number;
            let result = run(&agent, job);
            // Nobody listening: the plugin stopped meanwhile.
            let _ = done.send(Done { number, result });
        })
        .map(|_| ())
        .map_err(|e| format!("cannot start the request: {e}"))
}

fn run(agent: &ureq::Agent, job: Job) -> Result<Answer, String> {
    let mut b = http::Request::builder().method(job.method).uri(&job.url);
    for (k, v) in &job.headers {
        b = b.header(k, v);
    }
    let sent = match job.body {
        Some(body) => b.body(body).map_err(|e| e.to_string())?.with_agent(agent).configure().timeout_global(Some(job.timeout)).run(),
        None => b.body(()).map_err(|e| e.to_string())?.with_agent(agent).configure().timeout_global(Some(job.timeout)).run(),
    };
    let mut resp = sent.map_err(|e| explain(&e, job.timeout))?;
    let status = resp.status().as_u16();
    let headers = resp.headers().iter().map(|(k, v)| (k.as_str().to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect();
    let body = resp.body_mut().with_config().limit(ANSWER_MAX as u64).read_to_vec().map_err(|e| explain(&e, job.timeout))?;
    Ok(Answer { status, headers, body })
}

fn explain(e: &ureq::Error, timeout: Duration) -> String {
    match e {
        ureq::Error::Timeout(_) => format!("no answer within {} ms", timeout.as_millis()),
        ureq::Error::BodyExceedsLimit(_) => format!("the answer is bigger than {} MiB", ANSWER_MAX >> 20),
        ureq::Error::HostNotFound => "the host was not found".into(),
        ureq::Error::Io(io) => io.to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(rows: &[(&str, &[&str])]) -> Policy {
        Policy::parse(&rows.iter().map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect())).collect())
    }

    #[test]
    fn nothing_is_reachable_until_a_host_is_listed() {
        let none = Policy::default();
        assert!(none.is_empty());
        assert_eq!(none.allows("hooks", "example.org", 443, 443), None);
        let e = prepare(&none, "hooks", 1, "GET", "https://example.org/x", vec![], None, None).err().unwrap();
        assert!(e.contains("no network access") && e.contains("hooks = [\"example.org\"]"), "{e}");

        let p =
            policy(&[("hooks", &["example.org", "*.example.net", "api.test:8443", "localhost:*", "[::1]:9000", "10.0.0.5"]), ("*", &["status.example.com"])]);
        // The very host, on the scheme's own port only.
        assert_eq!(p.allows("hooks", "example.org", 443, 443), Some(Trust::Named));
        assert_eq!(p.allows("hooks", "EXAMPLE.org.", 80, 80), Some(Trust::Named));
        assert_eq!(p.allows("hooks", "example.org", 8080, 443), None);
        assert_eq!(p.allows("hooks", "www.example.org", 443, 443), None);
        // A * covers what is under the name, not the name itself, and never another name
        // that merely ends the same way.
        assert_eq!(p.allows("hooks", "a.b.example.net", 443, 443), Some(Trust::Wide));
        assert_eq!(p.allows("hooks", "example.net", 443, 443), None);
        assert_eq!(p.allows("hooks", "badexample.net", 443, 443), None);
        // Ports.
        assert_eq!(p.allows("hooks", "api.test", 8443, 443), Some(Trust::Named));
        assert_eq!(p.allows("hooks", "api.test", 443, 443), None);
        assert_eq!(p.allows("hooks", "localhost", 12345, 80), Some(Trust::Named));
        assert_eq!(p.allows("hooks", "[::1]", 9000, 80), Some(Trust::Named));
        assert_eq!(p.allows("hooks", "0:0:0:0:0:0:0:1", 9000, 80), Some(Trust::Named));
        assert_eq!(p.allows("hooks", "10.0.0.5", 80, 80), Some(Trust::Named));
        // Another plugin has only what `*` gives everyone.
        assert_eq!(p.allows("other", "example.org", 443, 443), None);
        assert_eq!(p.allows("other", "status.example.com", 443, 443), Some(Trust::Named));
        let e = prepare(&p, "other", 1, "GET", "https://example.org/x", vec![], None, None).err().unwrap();
        assert!(e.contains("has not allowed plugin other to reach example.org"), "{e}");

        assert!(allowed(&p, "hooks", "https://example.org/a?b=c"));
        assert!(!allowed(&p, "hooks", "ftp://example.org/"));
        assert!(!allowed(&p, "hooks", "https://user:pw@example.org/"));
        assert!(!allowed(&p, "hooks", "not an address"));
        assert!(allowed(&p, "hooks", "tcp://api.test:8443") && allowed(&p, "hooks", "tcp://[::1]:9000"));
        assert!(!allowed(&p, "hooks", "tcp://example.org:443") && !allowed(&p, "hooks", "tcp://example.org"));
    }

    #[test]
    fn entries_that_make_no_sense_are_left_out() {
        for bad in ["", "https://example.org", "example.org/path", "exa*mple.org", "*.", "host:port", "[::1", "sp ace.org"] {
            assert!(rule(bad).is_err(), "{bad:?} should be refused");
        }
        assert_eq!(rule("*").unwrap(), Rule { host: HostPat::Any, port: PortPat::Usual });
        assert_eq!(rule("*:*").unwrap(), Rule { host: HostPat::Any, port: PortPat::Any });
        assert_eq!(rule(" Example.ORG ").unwrap(), Rule { host: HostPat::Exactly("example.org".into()), port: PortPat::Usual });
        assert_eq!(rule("::1").unwrap(), Rule { host: HostPat::Exactly("::1".into()), port: PortPat::Usual });
        let p = policy(&[("a", &["https://nope", "ok.example"])]);
        assert_eq!(p.allows("a", "ok.example", 443, 443), Some(Trust::Named));
        assert!(policy(&[("a", &["https://nope"])]).is_empty());
        for bad in ["", "x", "0", "8192x", "example.org:1", "1.2.3.4"] {
            assert!(port_to_listen_on(bad).is_err(), "{bad:?} should be refused");
        }
        let p = policy(&[("votes", &["listen 8192", "listen nothing"]), ("a", &["ok.example"])]);
        assert!(!p.is_empty() && p.plugins() == ["a", "votes"] && p.listens["votes"].len() == 1);
    }

    #[test]
    fn a_wide_pattern_never_opens_the_local_network() {
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.20",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
            "64:ff9b:1::808:808",
            "::127.0.0.1",
            "2002:a00:1::1",
            "2001:0:808:808::1",
            "fec0::1",
            "::",
        ] {
            assert!(!public(private.parse().unwrap()), "{private} is not out on the internet");
        }
        for out in ["1.1.1.1", "93.184.216.34", "2606:4700:4700::1111", "::ffff:8.8.8.8"] {
            assert!(public(out.parse().unwrap()), "{out} is out on the internet");
        }
    }

    #[test]
    fn requests_are_checked_before_they_travel() {
        let p = policy(&[("hooks", &["example.org"])]);
        let ok = |m: &str, h: Vec<(&str, &str)>, b: Option<Vec<u8>>| {
            prepare(&p, "hooks", 7, m, "https://example.org/x", h.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), b, None)
        };
        let job = ok("post", vec![("Content-Type", "application/json")], Some(b"{}".to_vec())).ok().unwrap();
        assert_eq!((job.number, job.method.as_str(), job.timeout), (7, "POST", Duration::from_secs(10)));
        assert!(ok("TRACE", vec![], None).is_err());
        assert!(ok("GET", vec![], Some(vec![1])).err().unwrap().contains("no body"));
        assert!(ok("POST", vec![], Some(vec![0; BODY_MAX + 1])).err().unwrap().contains("bigger than 1 MiB"));
        assert!(ok("GET", vec![("Host", "other.example")], None).err().unwrap().contains("server's to set"));
        assert!(ok("GET", vec![("bad name", "x")], None).is_err());
        assert!(ok("GET", vec![("x", "line\nbreak")], None).is_err());
        let slow = prepare(&p, "hooks", 1, "GET", "https://example.org/", vec![], None, Some(10_000_000)).ok().unwrap();
        assert_eq!(slow.timeout, Duration::from_secs(60));
    }

    /// A tiny web server for one request: answers with `reply` and hands back what it was sent.
    fn serve_once(reply: &'static str) -> (u16, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            // Headers, then as much body as Content-Length says.
            loop {
                let n = s.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_ascii_lowercase();
                if let Some(end) = text.find("\r\n\r\n") {
                    let want: usize =
                        text.split("content-length: ").nth(1).and_then(|t| t.split("\r\n").next()).and_then(|t| t.trim().parse().ok()).unwrap_or(0);
                    if got.len() >= end + 4 + want {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            s.write_all(reply.as_bytes()).unwrap();
            String::from_utf8_lossy(&got).into_owned()
        });
        (port, h)
    }

    fn roundtrip(p: Policy, method: &str, url: &str, body: Option<Vec<u8>>) -> Result<Answer, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        let job = prepare(&p, "hooks", 3, method, url, vec![("X-Token".into(), "abc".into())], body, Some(5000))?;
        send(agent(Arc::new(p), "hooks"), job, tx)?;
        let done = rx.recv_timeout(Duration::from_secs(20)).expect("an answer or an error arrives");
        assert_eq!(done.number, 3);
        done.result
    }

    #[test]
    fn a_request_travels_and_its_answer_comes_back() {
        let (port, server) =
            serve_once("HTTP/1.1 201 Created\r\nContent-Type: text/plain\r\nX-Kind: test\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
        let p = policy(&[("hooks", &[&format!("127.0.0.1:{port}")])]);
        let a = roundtrip(p, "POST", &format!("http://127.0.0.1:{port}/hook?x=1"), Some(b"{\"a\":1}".to_vec())).expect("the request works");
        assert_eq!((a.status, a.body.as_slice()), (201, &b"hello"[..]));
        assert!(a.headers.contains(&("x-kind".to_string(), "test".to_string())), "{:?}", a.headers);
        let seen = server.join().unwrap();
        assert!(seen.starts_with("POST /hook?x=1 HTTP/1.1\r\n"), "{seen}");
        let lower = seen.to_ascii_lowercase();
        assert!(lower.contains("x-token: abc\r\n") && lower.contains("user-agent: flint-plugin/hooks\r\n"), "{seen}");
        assert!(seen.ends_with("{\"a\":1}"), "{seen}");
    }

    #[test]
    fn a_redirect_is_an_answer_and_an_error_status_too() {
        let (port, server) = serve_once("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let p = policy(&[("hooks", &[&format!("127.0.0.1:{port}")])]);
        let a = roundtrip(p, "GET", &format!("http://127.0.0.1:{port}/"), None).expect("a redirect is not followed, it is handed over");
        assert_eq!(a.status, 302);
        assert!(a.headers.iter().any(|(k, v)| k == "location" && v.ends_with("/elsewhere")));
        server.join().unwrap();

        let (port, server) = serve_once("HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\nConnection: close\r\n\r\noops");
        let p = policy(&[("hooks", &[&format!("127.0.0.1:{port}")])]);
        let a = roundtrip(p, "GET", &format!("http://127.0.0.1:{port}/"), None).expect("an error status is still an answer");
        assert_eq!((a.status, a.body.as_slice()), (500, &b"oops"[..]));
        server.join().unwrap();
    }

    #[test]
    fn a_wide_pattern_does_not_reach_this_machine() {
        // Nothing needs to listen: the address is refused before any connection.
        let p = policy(&[("hooks", &["*:*"])]);
        let e = roundtrip(p, "GET", "http://127.0.0.1:9/", None).err().expect("refused");
        assert!(e.contains("private network"), "{e}");
        let p = policy(&[("hooks", &["*:*"])]);
        let e = roundtrip(p, "GET", "http://localhost:9/", None).err().expect("refused");
        assert!(e.contains("private network"), "{e}");
    }

    #[test]
    fn nobody_answering_is_an_error_not_a_hang() {
        // A port nothing listens on.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let p = policy(&[("hooks", &[&format!("127.0.0.1:{free}")])]);
        assert!(roundtrip(p, "GET", &format!("http://127.0.0.1:{free}/"), None).is_err());
    }
}
