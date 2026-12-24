//! Java Edition online mode: the Mojang session server check that proves a player owns their
//! account (the key exchange before it is in keys.rs).

use uuid::Uuid;

#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Property {
    pub name: String,
    pub value: String,
    pub signature: Option<String>,
}

#[derive(Debug)]
pub struct Profile {
    pub uuid: Uuid,
    pub name: String,
    pub properties: Vec<Property>,
}

/// Ask the session server whether `name` joined with `hash`. `Ok(None)` means the player is
/// not authenticated; `Err` means the session server could not be reached. Blocking.
/// With `ip` (vanilla prevent-proxy-connections) the session server also checks that the
/// client authenticated from that address.
pub fn has_joined(base: &str, name: &str, hash: &str, ip: Option<std::net::IpAddr>) -> Result<Option<Profile>, String> {
    #[allow(deprecated)] // ring has no post-quantum key exchange; fine for this one request
    let _ = rustls::crypto::ring::default_provider().install_default();
    let url = has_joined_url(base, name, hash, ip);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut resp = agent.get(&url).call().map_err(|e| e.to_string())?;
    match resp.status().as_u16() {
        200 => {}
        204 | 403 | 404 => return Ok(None),
        s => return Err(format!("session server answered {s}")),
    }
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    parse_profile(&body)
}

/// Any visible letter may stand in a name.
fn url_encoded(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"_-.".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn has_joined_url(base: &str, name: &str, hash: &str, ip: Option<std::net::IpAddr>) -> String {
    let mut url = format!("{}/session/minecraft/hasJoined?username={}&serverId={}", base.trim_end_matches('/'), url_encoded(name), hash);
    if let Some(ip) = ip {
        // Java's `getHostAddress` (IPv6 written out in full), URL-encoded.
        url.push_str("&ip=");
        match ip.to_canonical() {
            std::net::IpAddr::V4(a) => url.push_str(&a.to_string()),
            std::net::IpAddr::V6(a) => url.push_str(&a.segments().map(|s| format!("{s:x}")).join("%3A")),
        }
    }
    url
}

/// A session server profile (`{"id", "name", "properties"}`); `Ok(None)` for an empty body.
pub fn parse_profile(body: &str) -> Result<Option<Profile>, String> {
    if body.trim().is_empty() {
        return Ok(None);
    }
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let uuid = v["id"].as_str().and_then(|s| Uuid::parse_str(s).ok()).ok_or("profile without id")?;
    let name = v["name"].as_str().ok_or("profile without name")?.to_string();
    let properties = v["properties"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    Some(Property {
                        name: p["name"].as_str()?.to_string(),
                        value: p["value"].as_str()?.to_string(),
                        signature: p["signature"].as_str().map(str::to_string),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(Profile { uuid, name, properties }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_joined_url_carries_the_client_address_when_asked() {
        assert_eq!(has_joined_url("https://s.example/", "Steve", "-1a2b", None), "https://s.example/session/minecraft/hasJoined?username=Steve&serverId=-1a2b");
        assert!(has_joined_url("https://s.example", "a&b=c", "ab", None).ends_with("?username=a%26b%3Dc&serverId=ab"));
        let v4 = "203.0.113.7".parse().unwrap();
        assert!(has_joined_url("https://s.example", "Steve", "ab", Some(v4)).ends_with("&serverId=ab&ip=203.0.113.7"));
        let v6 = "2001:db8::1".parse().unwrap();
        assert!(has_joined_url("https://s.example", "Steve", "ab", Some(v6)).ends_with("&ip=2001%3Adb8%3A0%3A0%3A0%3A0%3A0%3A1"));
        let mapped = "::ffff:203.0.113.7".parse().unwrap();
        assert!(has_joined_url("https://s.example", "Steve", "ab", Some(mapped)).ends_with("&ip=203.0.113.7"));
    }
}
