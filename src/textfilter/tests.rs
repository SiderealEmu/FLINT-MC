//! The chat filter against a stand-in for the service on this machine.

use super::*;
use std::io::{Read, Write};
use std::sync::mpsc;

#[derive(Clone, Debug)]
pub(crate) struct Request {
    pub path: String,
    head: String,
    pub body: String,
}

/// A web server that answers what `answer` says and remembers what it was asked.
pub(crate) struct Service {
    pub url: String,
    heard: Arc<Mutex<Vec<Request>>>,
}

impl Service {
    pub fn start(answer: impl Fn(&Request) -> (u16, String) + Send + Sync + 'static) -> Service {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let heard = Arc::new(Mutex::new(Vec::new()));
        let (log, answer) = (heard.clone(), Arc::new(answer));
        std::thread::spawn(move || {
            for s in l.incoming() {
                let (log, answer) = (log.clone(), answer.clone());
                std::thread::spawn(move || {
                    let mut s = s.unwrap();
                    let Some(r) = read_request(&mut s) else { return };
                    log.lock().push(r.clone());
                    let (status, body) = answer(&r);
                    let _ = write!(s, "HTTP/1.1 {status} So\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                });
            }
        });
        Service { url, heard }
    }

    /// The legacy service with a short list: "bad" is taken out, "awful" hides the whole text,
    /// "broken" makes the service fail.
    pub fn words() -> Service {
        Service::start(|r| {
            let body: Value = serde_json::from_str(&r.body).unwrap();
            let Some(text) = body["text"].as_str() else { return (204, String::new()) };
            if text.contains("broken") {
                return (500, "oh no".into());
            }
            if text.contains("awful") {
                return (200, r#"{"response":false}"#.into());
            }
            let hashes: Vec<String> = text.match_indices("bad").flat_map(|(i, _)| { let at = text[..i].encode_utf16().count(); at..at + 3 }).map(|i| i.to_string()).collect();
            if hashes.is_empty() {
                return (200, r#"{"response":true}"#.into());
            }
            (200, format!(r#"{{"response":false,"hashed":"","hashes":[{}]}}"#, hashes.join(",")))
        })
    }

    pub fn heard(&self) -> Vec<Request> {
        self.heard.lock().clone()
    }

    pub fn config(&self) -> String {
        format!(r#"{{"apiServer":"{}","apiKey":"secret"}}"#, self.url)
    }
}

fn read_request(s: &mut std::net::TcpStream) -> Option<Request> {
    s.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
    loop {
        if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&got[..end]).into_owned();
            let len: usize = head.to_ascii_lowercase().split("content-length: ").nth(1)?.lines().next()?.trim().parse().ok()?;
            if got.len() >= end + 4 + len {
                let body = String::from_utf8(got[end + 4..end + 4 + len].to_vec()).ok()?;
                return Some(Request { path: head.split(' ').nth(1)?.into(), head, body });
            }
        }
        match s.read(&mut buf).ok()? {
            0 => return None,
            n => got.extend_from_slice(&buf[..n]),
        }
    }
}

type Answers = mpsc::Receiver<(u64, Vec<Mask>)>;

fn filter(config: &str, version: i32) -> (Arc<TextFilter>, Answers) {
    let f = TextFilter::from_config(config, version).unwrap().unwrap();
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    f.answers_to(move |ticket, masks| drop(tx.lock().unwrap().send((ticket, masks))));
    (f, rx)
}

fn next(rx: &Answers) -> (u64, Vec<Mask>) {
    rx.recv_timeout(Duration::from_secs(20)).expect("an answer")
}

fn writer(n: u128) -> Writer {
    Writer { uuid: Uuid::from_u128(n), name: format!("p{n}").into() }
}

fn partial(units: &[i64]) -> Mask {
    Mask::of(units, 1000)
}

#[test]
fn masks_hide_what_is_out() {
    let m = Mask::of(&[1, 2, 5, 900], 6);
    assert_eq!(m, Mask::Partial([0b100110].into()));
    assert_eq!(m.apply("abcdef").as_deref(), Some("a##de#"));
    // Java counts in UTF-16 units: the first sign takes two.
    assert_eq!(Mask::of(&[2], 4).apply("\u{1f600}bc").as_deref(), Some("\u{1f600}#c"));
    assert_eq!((Mask::Full.apply("x"), Mask::Full.or_empty("x")), (None, String::new()));
    assert_eq!(Mask::Pass.apply("x").as_deref(), Some("x"));
    assert_eq!(Mask::of(&[], 100), Mask::Partial([].into()));
    assert_eq!(partial(&[64]), Mask::Partial([0, 0, 0, 0, 0, 0, 0, 0, 1].into()));
    let shown = m.formatted("abcdef").unwrap();
    assert_eq!(shown.to_plain(), "a##de#");
    let parts = shown.0.as_compound().unwrap().list("extra").unwrap();
    let grey = parts[1].as_compound().unwrap();
    assert_eq!((parts.len(), grey.str("text"), grey.str("color")), (4, Some("##"), Some("dark_gray")));
}

#[test]
fn links_are_resolved() {
    let r = |a, b| resolve(a, b).unwrap();
    assert_eq!(r("https://a.b:8/x/y?q", "/v1/chat"), "https://a.b:8/v1/chat");
    assert_eq!(r("https://a.b", "/v1/chat"), "https://a.b/v1/chat");
    assert_eq!(r("https://a.b/x/y", "z"), "https://a.b/x/z");
    assert_eq!(r("https://a.b", "z"), "https://a.b/z");
    assert_eq!(r("https://a.b", "http://c/z"), "http://c/z");
    assert!(resolve("a.b", "/z").is_err());
}

#[test]
fn settings_that_are_wrong_are_refused() {
    let why = |c: &str, v| TextFilter::from_config(c, v).unwrap_err();
    assert!(TextFilter::from_config("  ", 0).unwrap().is_none());
    assert_eq!(why("{}", 2), "unsupported text_filtering_version");
    assert!(why("{", 0).contains("not JSON"));
    assert_eq!(why("{}", 0), "Missing apiServer, expected to find a string");
    assert_eq!(why(r#"{"apiServer":"https://a"}"#, 0), "Missing apiKey, expected to find a string");
    assert_eq!(why(r#"{"apiServer":"https://a","apiKey":""}"#, 0), "Missing API key");
    assert!(why(r#"{"apiServer":"https://a","apiKey":"k","maxConcurrentRequests":0}"#, 0).contains("maxConcurrentRequests"));
    let safety = r#"{"apiServer":"https://a","apiPath":"/x","scope":"s","applicationId":"i","tenantId":"t","certificatePath":"/nowhere.p12","fullyFilteredEvents":[]}"#;
    assert!(why(safety, 1).starts_with("Failed to open certificate file /nowhere.p12"));
}

#[test]
fn the_legacy_service_is_asked() {
    let s = Service::words();
    let (f, rx) = filter(&s.config(), 0);
    let who = writer(7);
    f.joined(who.clone());
    f.check(who.clone(), 1, vec!["so bad, \"bad\"".into(), "fine".into(), String::new()]);
    f.check(who.clone(), 2, vec!["awful".into(), "broken".into()]);
    f.left(who);
    assert_eq!(next(&rx), (1, vec![partial(&[3, 4, 5, 9, 10, 11]), Mask::Pass, Mask::Pass]));
    assert_eq!(next(&rx), (2, vec![Mask::Full, Mask::Full]));
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while s.heard().len() < 6 && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    let heard = s.heard();
    // One player's requests go out one after the other; nobody is asked about nothing.
    assert_eq!(heard.iter().map(|r| &*r.path).collect::<Vec<_>>(), ["/v1/join", "/v1/chat", "/v1/chat", "/v1/chat", "/v1/chat", "/v1/leave"]);
    let uuid = "00000000-0000-0000-0000-000000000007";
    assert_eq!(heard[0].body, format!(r#"{{"server":"","room":"Java:Chat","user_id":"{uuid}","user_display_name":"p7"}}"#));
    assert_eq!(heard[1].body, format!(r#"{{"rule":1,"server":"","room":"Java:Chat","player":"{uuid}","player_display_name":"p7","text":"so bad, \"bad\"","language":"*"}}"#));
    let head = heard[1].head.to_ascii_lowercase();
    for line in ["content-type: application/json; charset=utf-8", "accept: application/json", "authorization: basic c2vjcmv0", "user-agent: minecraft server26.4.1"] {
        assert!(head.lines().any(|l| l == line), "{line} in {head}");
    }
}

#[test]
fn how_much_may_be_taken_out_is_a_setting() {
    let s = Service::words();
    let ask = |extra: &str, text: &str| {
        let (f, rx) = filter(&s.config().replace("\"apiKey\"", &format!("{extra},\"apiKey\"")), 0);
        f.check(writer(1), 1, vec![text.into()]);
        next(&rx).1.remove(0)
    };
    assert_eq!(ask(r#""hashesToDrop":-1"#, "bad"), partial(&[0, 1, 2]));
    assert_eq!(ask(r#""hashesToDrop":0"#, "bad"), Mask::Full);
    assert_eq!(ask(r#""hashesToDrop":0"#, "bad!"), partial(&[0, 1, 2]));
    assert_eq!(ask(r#""hashesToDrop":4"#, "bad"), partial(&[0, 1, 2]));
    assert_eq!(ask(r#""hashesToDrop":4"#, "bad bad"), Mask::Full);
    // Any other endpoint than v1/chat gets the newer body.
    ask(r#""endpoints":{"chat":"v2/chat"},"ruleId":5,"serverId":"s","roomId":"r""#, "hi");
    let last = s.heard().pop().unwrap();
    assert_eq!(last.path, "/v2/chat");
    let uuid = Uuid::from_u128(1);
    assert_eq!(last.body, format!(r#"{{"rule_id":"5","category":"s","subcategory":"r","user_id":"{uuid}","user_display_name":"p1","text":"hi","language":"*"}}"#));
}

#[test]
fn places_are_read_as_vanilla_does() {
    let (f, _) = filter(r#"{"apiServer":"https://a","apiKey":"k"}"#, 0);
    let mask = |places: Value| f.mask("abcd", places.as_array().unwrap());
    assert_eq!(mask(serde_json::json!(["1", 2.7])), Ok(partial(&[1, 2])));
    assert!(mask(serde_json::json!([1, -1])).is_err());
    assert!(mask(serde_json::json!(["a"])).is_err());
}

/// Players do not wait for each other's answers, but no more requests are under way than allowed.
#[test]
fn requests_run_side_by_side() {
    let under_way = Arc::new(Mutex::new((0, 0)));
    let count = under_way.clone();
    let s = Service::start(move |_| {
        {
            let mut c = count.lock();
            c.0 += 1;
            c.1 = c.1.max(c.0);
        }
        std::thread::sleep(Duration::from_millis(60));
        count.lock().0 -= 1;
        (200, r#"{"response":true}"#.into())
    });
    let (f, rx) = filter(&s.config().replace("{\"apiS", "{\"maxConcurrentRequests\":3,\"apiS"), 0);
    for n in 0..12 {
        f.check(writer(n % 6), n as u64, vec!["hi".into()]);
    }
    let got: Vec<u64> = (0..12).map(|_| next(&rx).0).collect();
    for n in 0..6 {
        assert!(got.iter().position(|t| *t == n) < got.iter().position(|t| *t == n + 6), "in order for each player: {got:?}");
    }
    let most = under_way.lock().1;
    assert!((2..=3).contains(&most), "{most} at once");
}

#[test]
fn the_player_safety_service_is_asked() {
    let s = Service::start(|r| {
        if r.path.ends_with("/token") {
            return (200, r#"{"token_type":"Bearer","expires_in":3599,"access_token":"the-token"}"#.into());
        }
        let body: Value = serde_json::from_str(&r.body).unwrap();
        let answer = match body["data"].as_str().unwrap() {
            "hi" => r#"{"result":{"filtered":false}}"#,
            "bad one" => r#"{"result":{"filtered":true,"events":[{"id":"mild"}],"redactedTextIndex":[0,1,2]}}"#,
            "event" => r#"{"result":{"filtered":true,"events":[{"id":"mild"},{"id":"grave"}],"redactedTextIndex":[0]}}"#,
            "nothing" => "{}",
            _ => r#"{"result":{}}"#,
        };
        (200, answer.into())
    });
    let file = std::env::temp_dir().join(format!("flint-filter-{}.p12", std::process::id()));
    std::fs::write(&file, include_bytes!("test_certificate.p12")).unwrap();
    sign_in::TEST_LOGIN.with(|l| *l.borrow_mut() = Some(s.url.clone()));
    let config = serde_json::json!({
        "apiServer": s.url, "apiPath": "/check/text", "scope": "a scope", "applicationId": "app", "tenantId": "tenant", "serverId": "s",
        "certificatePath": file.to_str().unwrap(), "certificatePassword": "flint", "fullyFilteredEvents": ["grave"],
    });
    let (f, rx) = filter(&config.to_string(), 1);
    f.joined(writer(1));
    f.check(writer(1), 1, ["hi", "bad one", "event", "nothing", "?"].map(String::from).to_vec());
    // Without a list of places all of the text is let through, as vanilla does.
    assert_eq!(next(&rx).1, [Mask::Pass, partial(&[0, 1, 2]), Mask::Full, Mask::Full, Mask::Pass]);
    let _ = std::fs::remove_file(&file);

    // One token does for all of them, and nobody hears who joins.
    let heard = s.heard();
    assert_eq!(heard.iter().filter(|r| r.path == "/tenant/oauth2/v2.0/token").count(), 1);
    assert_eq!(heard.len(), 6);
    let uuid = Uuid::from_u128(1);
    assert_eq!(heard[1].path, "/check/text");
    assert_eq!(heard[1].body, format!(r#"{{"userId":"{uuid}","userDisplayName":"p1","server":"s","room":"Java:Chat","area":"JavaChatRealms","data":"hi","language":"*"}}"#));
    assert!(heard[1].head.to_ascii_lowercase().contains("authorization: bearer the-token"));

    // Who asks for the token proves it with the certificate's key.
    let form: HashMap<_, _> = heard[0].body.split('&').filter_map(|f| f.split_once('=')).collect();
    assert_eq!((form["grant_type"], form["client_id"]), ("client_credentials", "app"));
    let parts: Vec<&str> = form["client_assertion"].split('.').collect();
    let url64 = &base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let json = |s: &str| -> Value { serde_json::from_slice(&url64.decode(s).unwrap()).unwrap() };
    let (header, claims) = (json(parts[0]), json(parts[1]));
    assert_eq!((header["alg"].as_str(), claims["iss"].as_str(), claims["sub"].as_str()), (Some("RS256"), Some("app"), Some("app")));
    assert_eq!(claims["aud"].as_str().unwrap(), format!("{}/tenant/oauth2/v2.0/token", s.url));
    assert_eq!(claims["exp"].as_i64().unwrap() - claims["nbf"].as_i64().unwrap(), 600);
    let certificate = base64::engine::general_purpose::STANDARD.decode(header["x5c"][0].as_str().unwrap()).unwrap();
    let thumbprint = base64::engine::general_purpose::STANDARD.encode(ring::digest::digest(&ring::digest::SHA256, &certificate));
    assert_eq!(header["x5t#S256"].as_str(), Some(&*thumbprint));
    let (_, key) = crate::management::pkcs12::read(include_bytes!("test_certificate.p12"), "flint").unwrap();
    let key = ring::signature::RsaKeyPair::from_pkcs8(key.secret_der()).unwrap();
    use ring::signature::KeyPair;
    let public = ring::signature::UnparsedPublicKey::new(&ring::signature::RSA_PKCS1_2048_8192_SHA256, key.public_key().as_ref());
    public.verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &url64.decode(parts[2]).unwrap()).expect("signed with the key");
}
