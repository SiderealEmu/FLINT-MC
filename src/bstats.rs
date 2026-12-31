//! bStats (https://bstats.org) counts how many servers run Flint. Every half hour a server tells it
//! a random number of its own, how many players are online, Flint's version, and the machine's
//! system, architecture and number of cores; bStats adds the country the message comes from. No
//! names, addresses, chat or anything of the world. `[bstats] enabled = false` turns it off.
//!
//! What is sent and when is what bStats' own Java class (`MetricsBase`) does, because they ask
//! everybody to keep to that.

use crate::config::Config;
use crate::machine;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use uuid::Uuid;

/// Flint's number at bStats ("Server Implementation"). None: it is not listed there yet, and
/// nothing is sent. (They want to be asked before a server is listed that is no fork of another.)
const SERVICE: Option<u32> = None;
const URL: &str = "https://bstats.org/api/v2/data/server-implementation";
const EVERY: Duration = Duration::from_secs(30 * 60);
/// The random number of this server, next to `ops.json`. With another one it counts as another server.
const FILE: &str = "bstats-id.txt";
/// For tests: an address that gets the reports instead of bStats, one a second.
const TEST: &str = "FLINT_TEST_BSTATS";

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// Each report goes into the log, too.
    pub log_reports: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { enabled: true, log_reports: false }
    }
}

/// What decides whether this server is one to be counted, besides the setting.
struct Here {
    /// Made by GitHub from a commit, as the builds people download are. Who builds Flint
    /// themselves is mostly working on it.
    published: bool,
    /// The variable `CI`: one of the servers that tests on GitHub and the like start.
    ci: Option<String>,
    /// The variable `DO_NOT_TRACK`, by which many programs are told at once.
    do_not_track: Option<String>,
}

impl Here {
    fn look() -> Here {
        let var = |name| std::env::var_os(name).map(|v| v.to_string_lossy().into_owned());
        Here { published: option_env!("FLINT_COMMIT").is_some_and(|c| !c.is_empty()), ci: var("CI"), do_not_track: var("DO_NOT_TRACK") }
    }

    fn counts(&self) -> bool {
        let set = |v: &Option<String>| v.as_deref().is_some_and(|v| !matches!(v.trim(), "" | "0" | "false"));
        self.published && !set(&self.ci) && !set(&self.do_not_track)
    }
}

struct Reports {
    url: String,
    service: u32,
    server: Uuid,
    log: bool,
    online: Arc<AtomicUsize>,
}

/// Begins to report, if this server is to. The reports end when what is returned is aborted (a
/// server that a live update has replaced says nothing more).
pub fn start(cfg: &Config, online: Arc<AtomicUsize>) -> Option<tokio::task::AbortHandle> {
    if !cfg.bstats.enabled {
        return None;
    }
    let test = std::env::var(TEST).ok();
    let (url, service) = match &test {
        Some(url) => (url.clone(), 1),
        None => (URL.to_string(), SERVICE.filter(|_| Here::look().counts())?),
    };
    let server = match own_id(Path::new(FILE)) {
        Ok((id, new)) => {
            if new {
                log::info!(
                    "Flint counts how many servers run it: every half hour this one tells bStats (https://bstats.org) how many players are online, its version, and the machine's system and number of cores. No names, addresses, chat or worlds. To turn it off, set enabled = false under [bstats] in flint.toml"
                );
            }
            id
        }
        // (With a new number at each start, one server would count as many.)
        Err(e) => {
            log::warn!("Could not keep {FILE}, so this server is not counted at bStats: {e}");
            return None;
        }
    };
    let reports = Arc::new(Reports { url, service, server, log: cfg.bstats.log_reports, online });
    let waits = if test.is_some() { [Duration::from_secs(1); 3] } else { waits(fastrand::f64(), fastrand::f64()) };
    Some(tokio::spawn(run(reports, waits)).abort_handle())
}

/// How long until the first report, from there to the second, and between all after that. Many
/// servers start at the full hour; chance spreads their reports.
fn waits(a: f64, b: f64) -> [Duration; 3] {
    [Duration::from_secs_f64(60.0 * (3.0 + a * 3.0)), EVERY.mul_f64(b), EVERY]
}

async fn run(reports: Arc<Reports>, [first, second, every]: [Duration; 3]) {
    let mut at = tokio::time::Instant::now() + first;
    let mut next = second;
    loop {
        tokio::time::sleep_until(at).await;
        let r = reports.clone();
        if let Ok(Err(e)) = tokio::task::spawn_blocking(move || r.send()).await {
            // (Nobody's trouble but ours: the next one may get there.)
            log::debug!("bStats did not get this report: {e}");
        }
        at += next;
        next = every;
    }
}

impl Reports {
    fn say(&self) -> Value {
        let (system, version) = machine::system();
        json!({
            "serverUUID": self.server,
            "metricsVersion": env!("CARGO_PKG_VERSION"),
            "osName": system,
            "osVersion": version,
            "osArch": std::env::consts::ARCH,
            "coreCount": machine::cores(),
            "service": {
                "id": self.service,
                "customCharts": [
                    { "chartId": "players", "data": { "value": self.online.load(Ordering::Relaxed) } },
                    { "chartId": "flintVersion", "data": { "value": env!("CARGO_PKG_VERSION") } },
                ],
            },
        })
    }

    /// Blocking.
    fn send(&self) -> Result<(), String> {
        use std::io::Write;
        let text = self.say().to_string();
        if self.log {
            log::info!("Report to bStats: {text}");
        }
        let mut body = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        body.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        let body = body.finish().map_err(|e| e.to_string())?;
        #[allow(deprecated)] // ring has no post-quantum key exchange; fine for this one request
        let _ = rustls::crypto::ring::default_provider().install_default();
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).http_status_as_error(false).build().into();
        let answer = agent
            .post(&self.url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .header("Content-Encoding", "gzip")
            .header("User-Agent", concat!("Flint/", env!("CARGO_PKG_VERSION")))
            .send(&body[..])
            .map_err(|e| e.to_string())?;
        match answer.status().as_u16() {
            200..300 => Ok(()),
            // (One report counts in each half hour of the clock; after a restart there may be two.)
            429 => Ok(()),
            s => Err(format!("answered {s}")),
        }
    }
}

/// This server's number, and whether it has only got it now.
fn own_id(file: &Path) -> std::io::Result<(Uuid, bool)> {
    match std::fs::read_to_string(file) {
        Ok(text) => {
            if let Ok(id) = Uuid::parse_str(text.trim()) {
                return Ok((id, false));
            }
        }
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData) => {}
        Err(e) => return Err(e),
    }
    let id = Uuid::new_v4();
    std::fs::write(file, format!("{id}\n"))?;
    Ok((id, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    #[test]
    fn it_is_on_unless_told_otherwise() {
        let read = |text: &str| toml::from_str::<Config>(text).unwrap().bstats;
        assert_eq!(read(""), Settings { enabled: true, log_reports: false });
        assert_eq!(read(crate::config::DEFAULT_FILE), read(""));
        assert!(!read("[bstats]\nenabled = false").enabled);
    }

    #[test]
    fn servers_of_tests_are_not_counted() {
        let here = |published, ci: Option<&str>, no: Option<&str>| Here { published, ci: ci.map(Into::into), do_not_track: no.map(Into::into) }.counts();
        assert!(here(true, None, None) && here(true, Some(""), Some("0")) && here(true, Some("false"), None));
        assert!(!here(false, None, None) && !here(true, Some("true"), None) && !here(true, None, Some("1")));
    }

    #[test]
    fn the_times_are_those_of_bstats() {
        let min = |m: f64| Duration::from_secs_f64(m * 60.0);
        assert_eq!(waits(0.0, 0.0), [min(3.0), min(0.0), min(30.0)]);
        assert_eq!(waits(1.0, 1.0), [min(6.0), min(30.0), min(30.0)]);
    }

    #[test]
    fn a_server_keeps_its_number() {
        let file = std::env::temp_dir().join(format!("flint-bstats-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let (id, new) = own_id(&file).unwrap();
        assert!(new && id.get_version_num() == 4);
        assert_eq!(own_id(&file).unwrap(), (id, false));
        // What is no number makes way for one.
        std::fs::write(&file, "what?").unwrap();
        assert!(own_id(&file).unwrap().1);
        std::fs::remove_file(&file).unwrap();
        assert!(own_id(&file.join("no such folder")).is_err());
    }

    /// Answers one request with `status`; what came: the head and the body.
    fn stand_in(status: &'static str) -> (String, std::thread::JoinHandle<(String, Vec<u8>)>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/v2/data/server-implementation", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let mut conn = BufReader::new(listener.accept().unwrap().0);
            let (mut head, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                conn.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                let line = line.to_ascii_lowercase();
                if let Some(n) = line.strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                head += &line;
            }
            let mut body = vec![0; length];
            conn.read_exact(&mut body).unwrap();
            write!(conn.get_mut(), "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            (head, body)
        });
        (url, served)
    }

    #[test]
    fn a_report_says_this_and_nothing_else() {
        let (url, served) = stand_in("200 OK");
        let server = Uuid::new_v4();
        let reports = Reports { url, service: 4242, server, log: false, online: Arc::new(AtomicUsize::new(7)) };
        reports.send().unwrap();
        let (head, body) = served.join().unwrap();
        assert!(head.starts_with("post /api/v2/data/server-implementation http/1.1"), "{head}");
        assert!(head.contains("content-encoding: gzip") && head.contains("content-type: application/json"), "{head}");
        let mut text = String::new();
        flate2::read::GzDecoder::new(&body[..]).read_to_string(&mut text).unwrap();
        let mut said: Value = serde_json::from_str(&text).unwrap();
        // (What the machine says of itself is the machine's.)
        let said = said.as_object_mut().unwrap();
        for key in ["osName", "osVersion"] {
            assert!(said.remove(key).is_some_and(|v| v.is_string()), "{key}");
        }
        assert!(said.remove("coreCount").is_some_and(|n| n.as_u64().is_some_and(|n| n > 0)));
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            Value::Object(said.clone()),
            json!({
                "serverUUID": server.to_string(),
                "metricsVersion": version,
                "osArch": std::env::consts::ARCH,
                "service": { "id": 4242, "customCharts": [
                    { "chartId": "players", "data": { "value": 7 } },
                    { "chartId": "flintVersion", "data": { "value": version } },
                ] },
            })
        );
    }

    #[test]
    fn a_report_that_is_one_too_many_is_no_failure() {
        for (status, good) in [("429 Too Many Requests", true), ("404 Not Found", false), ("500 Internal Server Error", false)] {
            let (url, served) = stand_in(status);
            let reports = Reports { url, service: 1, server: Uuid::nil(), log: false, online: Default::default() };
            assert_eq!(reports.send().is_ok(), good, "{status}");
            served.join().unwrap();
        }
    }
}
