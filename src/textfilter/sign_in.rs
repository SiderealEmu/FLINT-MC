//! Signing in to Microsoft for the Player Safety Service, as MSAL does for an application with
//! a certificate: a signed statement of who asks (a JWT) is traded for a token that lasts about
//! an hour.

use crate::management::{Obj, array, pkcs12, quote};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use parking_lot::Mutex;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const LOGIN: &str = "https://login.microsoftonline.com";
/// A token this close to its end is replaced.
const MARGIN: Duration = Duration::from_secs(300);

pub(super) struct SignIn {
    url: String,
    application: String,
    scope: String,
    key: RsaKeyPair,
    /// The certificate and those that vouch for it, in base64.
    certificates: Vec<String>,
    /// The SHA-256 of the first, in base64.
    thumbprint: String,
    token: Mutex<Option<(String, Instant)>>,
}

impl SignIn {
    pub fn new(tenant: String, application: String, scope: String, certificate: &str, password: &str) -> Result<SignIn, String> {
        let bad = |e: String| format!("Failed to open certificate file {certificate}: {e}");
        let der = std::fs::read(certificate).map_err(|e| bad(e.to_string()))?;
        let (certificates, key) = pkcs12::read(&der, password).map_err(bad)?;
        let key = RsaKeyPair::from_pkcs8(key.secret_der()).map_err(|e| bad(format!("its key is not an RSA key ({e})")))?;
        let first = certificates.first().ok_or_else(|| bad("it holds no certificate".into()))?;
        let thumbprint = STANDARD.encode(ring::digest::digest(&ring::digest::SHA256, first));
        let certificates = certificates.iter().map(|c| STANDARD.encode(c)).collect();
        Ok(SignIn { url: format!("{}/{tenant}/oauth2/v2.0/token", login()), application, scope, key, certificates, thumbprint, token: Mutex::new(None) })
    }

    /// The token requests carry. Blocking, when there is none yet or it runs out.
    pub fn token(&self, agent: &ureq::Agent) -> Result<String, String> {
        let mut held = self.token.lock();
        if let Some((t, end)) = &*held
            && Instant::now() + MARGIN < *end
        {
            return Ok(t.clone());
        }
        let form = [
            ("grant_type", "client_credentials"),
            ("client_id", &self.application),
            ("scope", &self.scope),
            ("client_assertion_type", "urn:ietf:params:oauth:client-assertion-type:jwt-bearer"),
            ("client_assertion", &self.statement()?),
        ];
        let mut r = agent.post(&self.url).send_form(form).map_err(|e| format!("could not sign in: {e}"))?;
        let status = r.status();
        let body = r.body_mut().read_to_string().map_err(|e| format!("could not sign in: {e}"))?;
        let body: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
        let Some(token) = body["access_token"].as_str().filter(|_| status.is_success()) else {
            return Err(format!("could not sign in: {}", body["error_description"].as_str().map_or(status.to_string(), Into::into)));
        };
        let lasts = body["expires_in"].as_u64().or_else(|| body["expires_in"].as_str()?.parse().ok()).unwrap_or(0);
        *held = Some((token.to_string(), Instant::now() + Duration::from_secs(lasts)));
        Ok(token.to_string())
    }

    /// `JwtHelper.buildJwt`.
    fn statement(&self) -> Result<String, String> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let header = Obj::new().str("alg", "RS256").str("typ", "JWT").raw("x5c", &array(self.certificates.iter().map(|c| quote(c)))).str("x5t#S256", &self.thumbprint).done();
        let claims = Obj::new()
            .str("aud", &self.url)
            .str("iss", &self.application)
            .str("jti", &uuid::Uuid::new_v4().to_string())
            .int("nbf", now)
            .int("exp", now + 600)
            .str("sub", &self.application)
            .done();
        let said = format!("{}.{}", URL_SAFE_NO_PAD.encode(header), URL_SAFE_NO_PAD.encode(claims));
        let mut signature = vec![0; self.key.public().modulus_len()];
        self.key.sign(&RSA_PKCS1_SHA256, &ring::rand::SystemRandom::new(), said.as_bytes(), &mut signature).map_err(|_| "could not sign the statement for signing in")?;
        Ok(format!("{said}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }
}

/// Where to sign in: Microsoft, but in unit tests a stand-in on this machine.
fn login() -> String {
    #[cfg(test)]
    if let Some(url) = TEST_LOGIN.with(|l| l.borrow().clone()) {
        return url;
    }
    LOGIN.into()
}

#[cfg(test)]
thread_local! {
    pub(super) static TEST_LOGIN: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}
