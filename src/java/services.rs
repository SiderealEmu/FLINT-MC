//! Mojang's keys for signed chat (authlib's `ServicesKeySet`): the public keys that
//! certify players' chat keys, fetched when the server starts and once a day after that.
//! While there are none, chat keys are ignored and enforce_secure_profile has no effect,
//! as in vanilla.

use crate::config::Config;
use base64::Engine;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::watch;

/// Public keys, PKCS#1.
pub type Keys = Arc<[Box<[u8]>]>;

#[derive(Clone, Default)]
struct State {
    /// The first try is over.
    tried: bool,
    keys: Option<Keys>,
}

struct Services {
    enforce: bool,
    state: watch::Receiver<State>,
}

static SERVICES: OnceLock<Services> = OnceLock::new();

/// Fetch the keys on a thread of their own (online mode only: without accounts nobody has
/// a chat key).
pub fn start(cfg: &Config) {
    if !cfg.online_mode {
        return;
    }
    let (tx, state) = watch::channel(State::default());
    if SERVICES.set(Services { enforce: cfg.enforce_secure_profile, state }).is_err() {
        return;
    }
    let url = format!("{}/publickeys", cfg.java.services_server.trim_end_matches('/'));
    let enforce = cfg.enforce_secure_profile;
    let run = move || {
        // `RetryableFetch`: again a day later, or after 5 minutes and then ever longer
        // while there is no answer yet.
        let mut failures = 0u32;
        loop {
            let wait = match fetch(&url) {
                Ok(keys) => {
                    tx.send_modify(|s| *s = State { tried: true, keys: Some(keys) });
                    Duration::from_secs(24 * 3600)
                }
                Err(e) => {
                    tx.send_modify(|s| s.tried = true);
                    if tx.borrow().keys.is_some() {
                        Duration::from_secs(24 * 3600)
                    } else {
                        let minutes = 5u64 << failures.min(6);
                        failures += 1;
                        let effect = if enforce { ": players' chat signatures can't be checked or required until they are here" } else { "" };
                        log::warn!("Could not fetch the keys for signed chat from {url} ({e}); trying again in {minutes} minutes{effect}");
                        Duration::from_secs(minutes * 60)
                    }
                }
            };
            std::thread::sleep(wait);
        }
    };
    if let Err(e) = std::thread::Builder::new().name("services-keys".into()).spawn(run) {
        log::warn!("Could not start the thread that fetches the keys for signed chat: {e}");
    }
}

/// Wait for the first try to be over (vanilla does not start before it): a player who
/// joins as the server starts must be told rightly whether chat is secure.
pub async fn ready() {
    if let Some(s) = SERVICES.get() {
        let _ = tokio::time::timeout(Duration::from_secs(10), s.state.clone().wait_for(|s| s.tried)).await;
    }
}

pub fn keys() -> Option<Keys> {
    SERVICES.get()?.state.borrow().keys.clone()
}

/// `MinecraftServer.usesAuthentication`: clients get their chat key only if the login packet says so.
pub fn online() -> bool {
    SERVICES.get().is_some()
}

/// `DedicatedServer.enforceSecureProfile`: the setting is on, the server is in online mode
/// and can check chat keys.
pub fn enforce_secure_chat() -> bool {
    SERVICES.get().is_some_and(|s| s.enforce && s.state.borrow().keys.is_some())
}

/// Blocking.
fn fetch(url: &str) -> Result<Keys, String> {
    #[allow(deprecated)] // ring has no post-quantum key exchange; fine for this one request
    let _ = rustls::crypto::ring::default_provider().install_default();
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).http_status_as_error(false).build().into();
    let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
    match resp.status().as_u16() {
        200 => parse(&resp.body_mut().read_to_string().map_err(|e| e.to_string())?),
        s => Err(format!("answered {s}")),
    }
}

/// `{"playerCertificateKeys": [{"publicKey": "<base64 X.509>"}], ...}`
fn parse(body: &str) -> Result<Keys, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let list = v["playerCertificateKeys"].as_array().ok_or("no playerCertificateKeys in the answer")?;
    let keys: Option<Vec<Box<[u8]>>> = list
        .iter()
        .map(|k| {
            let der = base64::engine::general_purpose::STANDARD.decode(k["publicKey"].as_str()?).ok()?;
            super::signed::rsa_from_spki(&der).map(Into::into)
        })
        .collect();
    match keys {
        Some(k) if !k.is_empty() => Ok(k.into()),
        _ => Err("no usable keys in the answer".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_key_list() {
        // A 512-bit key, enough to see its X.509 wrapping come off.
        const KEY: &str = "MFwwDQYJKoZIhvcNAQEBBQADSwAwSAJBAKj34GkxFhD90vcNLYLInFEX6Ppy1tPf9Cnzj4p4WGeKLs1Pt8QuKUpRKfFLfRYC9AIKjbJTWit+CqvjWYzvQwECAwEAAQ==";
        let keys = parse(&format!(r#"{{"profilePropertyKeys":[],"playerCertificateKeys":[{{"publicKey":"{KEY}"}}]}}"#)).unwrap();
        assert_eq!((keys.len(), keys[0].len(), &keys[0][..4]), (1, 74, &[0x30, 0x48, 0x02, 0x41][..]));
        assert!(parse(r#"{"playerCertificateKeys":[]}"#).is_err());
        assert!(parse(r#"{"playerCertificateKeys":[{"publicKey":"AAAA"}]}"#).is_err());
        assert!(parse("not json").is_err());
    }
}
