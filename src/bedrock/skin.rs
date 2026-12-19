//! Player skins for Bedrock viewers.
//!
//! A Bedrock player's skin arrives in its login (the client data JWT). It is checked and
//! encoded once, in the PlayerList wire format, and the same bytes are then sent to every
//! Bedrock client that sees the player. Players without a Bedrock skin (Java players) get a
//! built-in one, also encoded once.

use crate::net::buf::Put;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::sync::LazyLock;
use uuid::Uuid;

/// Largest image accepted for a skin, cape or animation (persona skins are up to 256×256).
const MAX_IMAGE_BYTES: usize = 512 * 512 * 4;
const MAX_ANIMATIONS: usize = 8;
const MAX_BLOB: usize = 1 << 20;

const DEFAULT_PATCH: &str = r#"{"geometry":{"default":"geometry.humanoid.custom"}}"#;

/// Encode the skin from a client data JWT's claims. `None` when it is missing or malformed,
/// in which case the player is shown with the built-in skin.
pub fn from_client_data(cd: &Value) -> Option<Box<[u8]>> {
    let b64 = |k: &str| -> Option<Vec<u8>> {
        let s = cd[k].as_str()?;
        if s.len() > MAX_IMAGE_BYTES * 4 / 3 + 4 {
            return None;
        }
        STANDARD.decode(s).ok()
    };
    let dim = |k: &str| cd[k].as_u64().unwrap_or(0).min(4096) as usize;
    let image_ok = |w: usize, h: usize, data: &[u8]| w * h * 4 == data.len() && data.len() <= MAX_IMAGE_BYTES;

    let (w, h) = (dim("SkinImageWidth"), dim("SkinImageHeight"));
    let data = b64("SkinData")?;
    if w == 0 || h == 0 || !image_ok(w, h, &data) {
        return None;
    }
    let patch = b64("SkinResourcePatch").filter(|p| !p.is_empty() && p.len() <= MAX_BLOB)?;
    let (mut cw, mut ch) = (dim("CapeImageWidth"), dim("CapeImageHeight"));
    let mut cape = b64("CapeData").unwrap_or_default();
    if !image_ok(cw, ch, &cape) {
        (cw, ch) = (0, 0);
        cape.clear();
    }
    let mut geometry = b64("SkinGeometryData").filter(|g| g.len() <= MAX_BLOB).unwrap_or_default();
    if geometry.is_empty() {
        geometry = b"{}".to_vec();
    }
    let engine = b64("SkinGeometryDataEngineVersion").filter(|g| g.len() <= 64).unwrap_or_default();
    let anim_data = b64("SkinAnimationData").filter(|g| g.len() <= MAX_BLOB).unwrap_or_default();

    let mut out = Vec::with_capacity(data.len() + cape.len() + geometry.len() + patch.len() + 256);
    out.str(&Uuid::new_v4().to_string()); // skin id: unique, so clients never reuse another player's cached skin
    out.uvar(patch.len() as u32);
    out.bytes(&patch);
    out.u32_le(w as u32);
    out.u32_le(h as u32);
    out.uvar(data.len() as u32);
    out.bytes(&data);

    // Animations (blinking eyes and the like): only well-formed ones are kept.
    let anims: Vec<(u32, u32, Vec<u8>, u32, f32, u32)> = cd["AnimatedImageData"]
        .as_array()
        .map(|a| {
            a.iter()
                .take(MAX_ANIMATIONS)
                .filter_map(|an| {
                    let (aw, ah) = (an["ImageWidth"].as_u64()? as usize, an["ImageHeight"].as_u64()? as usize);
                    let img = STANDARD.decode(an["Image"].as_str()?).ok()?;
                    if !image_ok(aw, ah, &img) {
                        return None;
                    }
                    let kind = an["Type"].as_u64().unwrap_or(0) as u32;
                    let frames = an["Frames"].as_f64().unwrap_or(1.0) as f32;
                    let expr = an["AnimationExpression"].as_u64().unwrap_or(0) as u32;
                    Some((aw as u32, ah as u32, img, kind, frames, expr))
                })
                .collect()
        })
        .unwrap_or_default();
    out.uvar(anims.len() as u32);
    for (aw, ah, img, kind, frames, expr) in &anims {
        out.u32_le(*aw);
        out.u32_le(*ah);
        out.uvar(img.len() as u32);
        out.bytes(img);
        out.uvar(*kind);
        out.f32_le(*frames);
        out.uvar(*expr);
    }

    out.u32_le(cw as u32);
    out.u32_le(ch as u32);
    out.uvar(cape.len() as u32);
    out.bytes(&cape);
    out.uvar(geometry.len() as u32);
    out.bytes(&geometry);
    out.uvar(engine.len() as u32);
    out.bytes(&engine);
    out.uvar(anim_data.len() as u32);
    out.bytes(&anim_data);
    let cape_id = cd["CapeId"].as_str().unwrap_or("");
    out.str(if cape.is_empty() { "" } else { cape_id });
    let full_id = cd["SkinId"].as_str().filter(|s| !s.is_empty() && s.len() <= 256).map(str::to_string).unwrap_or_else(|| Uuid::new_v4().to_string());
    out.str(&full_id);
    out.u8(if cd["ArmSize"].as_str() == Some("slim") { 0 } else { 1 });
    out.bytes(&argb(cd["SkinColor"].as_str().unwrap_or("")));
    // Persona pieces are not forwarded; the client renders the flattened skin image instead.
    out.uvar(0);
    out.uvar(0);
    out.bool(cd["PremiumSkin"].as_bool().unwrap_or(false));
    out.bool(cd["PersonaSkin"].as_bool().unwrap_or(false));
    out.bool(cd["CapeOnClassicSkin"].as_bool().unwrap_or(false));
    out.bool(false); // primary user
    out.bool(true); // override appearance
    out.str("True"); // trusted
    out.str(cd["ProfileHash"].as_str().filter(|s| s.len() <= 256).unwrap_or(""));
    Some(out.into_boxed_slice())
}

/// The built-in skin, for players who did not bring a Bedrock one.
pub fn default_skin() -> &'static [u8] {
    static SKIN: LazyLock<Box<[u8]>> = LazyLock::new(|| {
        let img = default_image();
        let mut out = Vec::with_capacity(img.len() + 256);
        out.str("flint-default-skin");
        out.str(DEFAULT_PATCH);
        out.u32_le(64);
        out.u32_le(64);
        out.uvar(img.len() as u32);
        out.bytes(&img);
        out.uvar(0); // animations
        out.u32_le(0);
        out.u32_le(0);
        out.uvar(0); // cape
        out.str("{}"); // geometry: the built-in humanoid
        out.str("0.0.0");
        out.uvar(0); // animation data
        out.str(""); // cape id
        out.str("flint-default-skin");
        out.u8(1); // wide arms
        out.bytes(&[0, 0, 0, 0]);
        out.uvar(0);
        out.uvar(0);
        out.bool(false);
        out.bool(false);
        out.bool(false);
        out.bool(false);
        out.bool(true);
        out.str("True");
        out.str("");
        out.into_boxed_slice()
    });
    &SKIN
}

/// "#AARRGGBB" (or "#RRGGBB") to the wire order gophertunnel uses for skin colours.
fn argb(s: &str) -> [u8; 4] {
    let hex = s.trim_start_matches('#');
    let v = u32::from_str_radix(hex, 16).unwrap_or(0);
    let v = if hex.len() <= 6 && !hex.is_empty() { v | 0xff00_0000 } else { v };
    let (a, r, g, b) = ((v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8, v as u8);
    [b, g, r, a]
}

/// A plain 64×64 humanoid skin: brown hair, cyan shirt, blue trousers, grey shoes.
fn default_image() -> Vec<u8> {
    const SKIN: [u8; 3] = [0xc6, 0x96, 0x7a];
    const HAIR: [u8; 3] = [0x3b, 0x26, 0x16];
    const SHIRT: [u8; 3] = [0x00, 0xa0, 0xa8];
    const PANTS: [u8; 3] = [0x3a, 0x3a, 0x96];
    const SHOES: [u8; 3] = [0x5a, 0x5a, 0x5a];
    const EYE: [u8; 3] = [0x2a, 0x4a, 0xa0];
    const WHITE: [u8; 3] = [0xf0, 0xf0, 0xf0];
    let mut img = vec![0u8; 64 * 64 * 4];
    let mut fill = |x0: usize, y0: usize, w: usize, h: usize, c: [u8; 3]| {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let i = (y * 64 + x) * 4;
                img[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 0xff]);
            }
        }
    };
    // Head (inner layer, 32×16): skin, with hair on top and around the upper sides.
    fill(0, 0, 32, 16, SKIN);
    fill(8, 0, 8, 8, HAIR); // top
    fill(0, 8, 32, 2, HAIR); // fringe all around
    fill(24, 8, 8, 8, HAIR); // back of the head
    fill(9, 12, 1, 1, WHITE);
    fill(10, 12, 1, 1, EYE);
    fill(13, 12, 1, 1, EYE);
    fill(14, 12, 1, 1, WHITE);
    // Body, arms and legs (right side at y 16..32, left side at y 48..64).
    fill(16, 16, 24, 16, SHIRT);
    fill(40, 16, 16, 16, SKIN);
    fill(40, 20, 16, 4, SHIRT); // sleeves
    fill(44, 16, 4, 4, SHIRT); // shoulder top
    fill(32, 48, 16, 16, SKIN);
    fill(32, 52, 16, 4, SHIRT);
    fill(36, 48, 4, 4, SHIRT);
    fill(0, 16, 16, 16, PANTS);
    fill(0, 29, 16, 3, SHOES);
    fill(8, 16, 4, 4, SHOES); // sole
    fill(16, 48, 16, 16, PANTS);
    fill(16, 61, 16, 3, SHOES);
    fill(24, 48, 4, 4, SHOES);
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_skin_round_trip_sizes() {
        let img = vec![7u8; 64 * 64 * 4];
        let cd = serde_json::json!({
            "SkinId": "abc", "SkinImageWidth": 64, "SkinImageHeight": 64,
            "SkinData": STANDARD.encode(&img),
            "SkinResourcePatch": STANDARD.encode(DEFAULT_PATCH),
            "CapeImageWidth": 1, "CapeImageHeight": 1, "CapeData": STANDARD.encode([1u8, 2, 3]),
            "ArmSize": "slim", "SkinColor": "#ffb37b62",
        });
        let s = from_client_data(&cd).expect("valid skin");
        assert!(s.len() > img.len());
        // A bad image size is refused rather than sent on.
        let mut bad = cd.clone();
        bad["SkinImageWidth"] = 32.into();
        assert!(from_client_data(&bad).is_none());
        assert!(default_skin().len() > 64 * 64 * 4);
        assert_eq!(argb("#ffb37b62"), [0x62, 0x7b, 0xb3, 0xff]);
    }
}
