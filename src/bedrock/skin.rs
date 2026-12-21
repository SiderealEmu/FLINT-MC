//! Player skins for Bedrock viewers.
//!
//! A Bedrock player's skin arrives in its login (the client data JWT), or in a PlayerSkin
//! packet when the player changes it while playing. It is checked and encoded once, in the
//! PlayerList wire format, and the same bytes are then sent to every Bedrock client that
//! sees the player. A Java player's skin is turned into the same format (`from_java`);
//! players with no skin at all get a built-in one.

use crate::net::buf::{DecodeError, DResult, Put, Reader};
use crate::skin::flatten::Source;
use crate::skin::image::Image;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::sync::LazyLock;
use uuid::Uuid;

/// Largest image accepted for a skin, cape or animation (persona skins are up to 256×256).
const MAX_IMAGE_BYTES: usize = 512 * 512 * 4;
const MAX_ANIMATIONS: usize = 8;
const MAX_BLOB: usize = 1 << 20;

const WIDE_PATCH: &str = r#"{"geometry":{"default":"geometry.humanoid.custom"}}"#;
const SLIM_PATCH: &str = r#"{"geometry":{"default":"geometry.humanoid.customSlim"}}"#;
/// The standard player models (wide and slim arms) and the cape, for skins that come without
/// a model of their own: Java skins and the built-in one.
const PLAYER_GEOMETRY: &str = include_str!("../../assets/bedrock_player_geometry.json");
/// Animation type 1: the face (blinking eyes) of a character creator skin.
const ANIMATION_FACE: u32 = 1;

/// A skin as Bedrock describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    /// The skin id on the wire; empty for a fresh one per encoding, so clients never reuse
    /// another player's cached skin.
    pub id: String,
    /// JSON naming the geometry the skin uses.
    pub patch: Vec<u8>,
    pub image: Image,
    pub animations: Vec<Animation>,
    pub cape: Option<Image>,
    pub geometry: Vec<u8>,
    pub engine: Vec<u8>,
    pub animation_data: Vec<u8>,
    pub cape_id: String,
    pub full_id: String,
    pub slim: bool,
    /// Skin colour, in wire order.
    pub colour: [u8; 4],
    pub premium: bool,
    pub persona: bool,
    pub cape_on_classic: bool,
    pub profile_hash: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub image: Image,
    pub kind: u32,
    pub frames: f32,
    pub expression: u32,
}

fn image(w: usize, h: usize, data: &[u8]) -> Option<Image> {
    (data.len() <= MAX_IMAGE_BYTES).then(|| Image::from_rgba(w as u32, h as u32, data)).flatten()
}

impl Skin {
    /// The skin in a client data JWT's claims. `None` when it is missing or malformed, in
    /// which case the player is shown with the built-in skin.
    pub fn from_client_data(cd: &Value) -> Option<Skin> {
        let b64 = |k: &str| -> Option<Vec<u8>> {
            let s = cd[k].as_str()?;
            if s.len() > MAX_IMAGE_BYTES * 4 / 3 + 4 {
                return None;
            }
            STANDARD.decode(s).ok()
        };
        let dim = |k: &str| cd[k].as_u64().unwrap_or(0).min(4096) as usize;
        let short = |k: &str| cd[k].as_str().filter(|s| s.len() <= 256).unwrap_or("").to_string();

        let img = image(dim("SkinImageWidth"), dim("SkinImageHeight"), &b64("SkinData")?)?;
        let patch = b64("SkinResourcePatch").filter(|p| !p.is_empty() && p.len() <= MAX_BLOB)?;
        let cape = image(dim("CapeImageWidth"), dim("CapeImageHeight"), &b64("CapeData").unwrap_or_default());
        let mut geometry = b64("SkinGeometryData").filter(|g| g.len() <= MAX_BLOB).unwrap_or_default();
        if geometry.is_empty() {
            geometry = b"{}".to_vec();
        }
        // Animations (blinking eyes and the like): only well-formed ones are kept.
        let animations = cd["AnimatedImageData"]
            .as_array()
            .map(|a| {
                a.iter()
                    .take(MAX_ANIMATIONS)
                    .filter_map(|an| {
                        let img = image(an["ImageWidth"].as_u64()? as usize, an["ImageHeight"].as_u64()? as usize, &STANDARD.decode(an["Image"].as_str()?).ok()?)?;
                        Some(Animation {
                            image: img,
                            kind: an["Type"].as_u64().unwrap_or(0) as u32,
                            frames: an["Frames"].as_f64().unwrap_or(1.0) as f32,
                            expression: an["AnimationExpression"].as_u64().unwrap_or(0) as u32,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Skin {
            id: String::new(),
            patch,
            image: img,
            animations,
            cape_id: if cape.is_some() { short("CapeId") } else { String::new() },
            cape,
            geometry,
            engine: b64("SkinGeometryDataEngineVersion").filter(|g| g.len() <= 64).unwrap_or_default(),
            animation_data: b64("SkinAnimationData").filter(|g| g.len() <= MAX_BLOB).unwrap_or_default(),
            full_id: Some(short("SkinId")).filter(|s| !s.is_empty()).unwrap_or_else(|| Uuid::new_v4().to_string()),
            slim: cd["ArmSize"].as_str() == Some("slim"),
            colour: argb(cd["SkinColor"].as_str().unwrap_or("")),
            premium: cd["PremiumSkin"].as_bool().unwrap_or(false),
            persona: cd["PersonaSkin"].as_bool().unwrap_or(false),
            cape_on_classic: cd["CapeOnClassicSkin"].as_bool().unwrap_or(false),
            profile_hash: short("ProfileHash"),
        })
    }

    /// A Java skin (already in the 64×64 layout) and cape as a Bedrock skin. `id` names the
    /// textures: the same skin gets the same id, so clients keep one copy.
    pub fn from_java(img: &Image, slim: bool, cape: Option<&Image>, id: &str) -> Skin {
        Skin {
            id: id.to_string(),
            patch: if slim { SLIM_PATCH } else { WIDE_PATCH }.as_bytes().to_vec(),
            image: img.clone(),
            animations: Vec::new(),
            cape: cape.cloned(),
            geometry: PLAYER_GEOMETRY.as_bytes().to_vec(),
            engine: super::VERSION_NAME.as_bytes().to_vec(),
            animation_data: Vec::new(),
            cape_id: if cape.is_some() { format!("{id}-cape") } else { String::new() },
            full_id: id.to_string(),
            slim,
            colour: [0; 4],
            premium: true,
            persona: false,
            cape_on_classic: cape.is_some(),
            profile_hash: String::new(),
        }
    }

    /// A skin from the wire (the PlayerSkin packet a client sends when its player picks
    /// another skin). The persona piece lists are read and dropped, as they are for a login.
    pub fn read(r: &mut Reader) -> DResult<Skin> {
        fn blob<'a>(r: &mut Reader<'a>, max: usize) -> DResult<&'a [u8]> {
            let n = r.uvar()? as usize;
            if n > max {
                return Err(DecodeError("skin field too long"));
            }
            r.take(n)
        }
        fn img(r: &mut Reader) -> DResult<Option<Image>> {
            let (w, h) = (r.u32_le()?.min(4096) as usize, r.u32_le()?.min(4096) as usize);
            let data = blob(r, MAX_IMAGE_BYTES)?;
            if data.is_empty() && w * h == 0 {
                return Ok(None);
            }
            image(w, h, data).map(Some).ok_or(DecodeError("skin image size"))
        }
        r.str(256)?; // skin id
        let patch = blob(r, MAX_BLOB)?.to_vec();
        let image = img(r)?.ok_or(DecodeError("skin without an image"))?;
        let n = r.uvar()? as usize;
        if n > 64 {
            return Err(DecodeError("too many skin animations"));
        }
        let mut animations = Vec::new();
        for _ in 0..n {
            let image = img(r)?;
            let (kind, frames, expression) = (r.uvar()?, r.f32_le()?, r.uvar()?);
            if let Some(image) = image.filter(|_| animations.len() < MAX_ANIMATIONS) {
                animations.push(Animation { image, kind, frames, expression });
            }
        }
        let cape = img(r)?;
        let mut geometry = blob(r, MAX_BLOB)?.to_vec();
        if geometry.is_empty() {
            geometry = b"{}".to_vec();
        }
        let engine = blob(r, 64)?.to_vec();
        let animation_data = blob(r, MAX_BLOB)?.to_vec();
        let cape_id = r.str(256)?.to_string();
        let full_id = r.str(256)?.to_string();
        let slim = r.u8()? == 0;
        let colour: [u8; 4] = r.take(4)?.try_into().map_err(|_| DecodeError("skin colour"))?;
        let pieces = r.uvar()?;
        if pieces > 256 {
            return Err(DecodeError("too many persona pieces"));
        }
        for _ in 0..pieces {
            r.str(256)?; // piece id
            r.u32_le()?; // piece type
            r.take(16)?; // pack id
            r.bool()?; // default
            r.str(256)?; // product id
        }
        let tints = r.uvar()?;
        if tints > 256 {
            return Err(DecodeError("too many persona tints"));
        }
        for _ in 0..tints {
            r.str(64)?; // piece type
            r.take(16)?; // four colours
        }
        let (premium, persona, cape_on_classic) = (r.bool()?, r.bool()?, r.bool()?);
        r.bool()?; // primary user
        r.bool()?; // override appearance
        r.str(8)?; // trusted
        let profile_hash = r.str(256)?.to_string();
        Ok(Skin {
            id: String::new(),
            patch,
            image,
            animations,
            cape_id: if cape.is_some() { cape_id } else { String::new() },
            cape,
            geometry,
            engine,
            animation_data,
            full_id: Some(full_id).filter(|s| !s.is_empty()).unwrap_or_else(|| Uuid::new_v4().to_string()),
            slim,
            colour,
            premium,
            persona,
            cape_on_classic,
            profile_hash,
        })
    }

    /// The skin in the PlayerList wire format.
    pub fn encode(&self) -> Box<[u8]> {
        let cape_len = self.cape.as_ref().map_or(0, |c| c.rgba.len());
        let mut out = Vec::with_capacity(self.image.rgba.len() + cape_len + self.geometry.len() + self.patch.len() + 256);
        if self.id.is_empty() {
            out.str(&Uuid::new_v4().to_string());
        } else {
            out.str(&self.id);
        }
        out.uvar(self.patch.len() as u32);
        out.bytes(&self.patch);
        put_image(&mut out, Some(&self.image));
        out.uvar(self.animations.len() as u32);
        for a in &self.animations {
            put_image(&mut out, Some(&a.image));
            out.uvar(a.kind);
            out.f32_le(a.frames);
            out.uvar(a.expression);
        }
        put_image(&mut out, self.cape.as_ref());
        out.uvar(self.geometry.len() as u32);
        out.bytes(&self.geometry);
        out.uvar(self.engine.len() as u32);
        out.bytes(&self.engine);
        out.uvar(self.animation_data.len() as u32);
        out.bytes(&self.animation_data);
        out.str(&self.cape_id);
        out.str(&self.full_id);
        out.u8(if self.slim { 0 } else { 1 });
        out.bytes(&self.colour);
        // Persona pieces are not forwarded; the client renders the flattened skin image instead.
        out.uvar(0);
        out.uvar(0);
        out.bool(self.premium);
        out.bool(self.persona);
        out.bool(self.cape_on_classic);
        out.bool(false); // primary user
        out.bool(true); // override appearance
        out.str("True"); // trusted
        out.str(&self.profile_hash);
        out.into_boxed_slice()
    }

    /// What turning this skin into a Java one needs.
    pub fn java_source(&self) -> Source<'_> {
        Source {
            image: &self.image,
            patch: &self.patch,
            geometry: &self.geometry,
            slim: self.slim,
            face: self.animations.iter().find(|a| a.kind == ANIMATION_FACE).map(|a| &a.image),
        }
    }
}

/// An encoded skin (PlayerList wire format) as a Java skin, if it can be one.
pub fn java_form(encoded: &[u8]) -> Option<crate::skin::flatten::JavaSkin> {
    let skin = Skin::read(&mut Reader::new(encoded)).ok()?;
    crate::skin::flatten::to_java(&skin.java_source())
}

fn put_image(out: &mut Vec<u8>, img: Option<&Image>) {
    match img {
        Some(i) => {
            out.u32_le(i.w);
            out.u32_le(i.h);
            out.uvar(i.rgba.len() as u32);
            out.bytes(&i.rgba);
        }
        None => {
            out.u32_le(0);
            out.u32_le(0);
            out.uvar(0);
        }
    }
}

/// The built-in skin, for players who did not bring one.
pub fn default_skin() -> &'static [u8] {
    static SKIN: LazyLock<Box<[u8]>> = LazyLock::new(|| {
        let img = Image::from_rgba(64, 64, &default_image()).expect("64x64");
        Skin::from_java(&img, false, None, "flint-default-skin").encode()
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

    fn client_data(img: &[u8]) -> Value {
        serde_json::json!({
            "SkinId": "abc", "SkinImageWidth": 64, "SkinImageHeight": 64,
            "SkinData": STANDARD.encode(img),
            "SkinResourcePatch": STANDARD.encode(SLIM_PATCH),
            "CapeImageWidth": 1, "CapeImageHeight": 1, "CapeData": STANDARD.encode([1u8, 2, 3]),
            "ArmSize": "slim", "SkinColor": "#ffb37b62",
            "AnimatedImageData": [{"ImageWidth": 2, "ImageHeight": 1, "Image": STANDARD.encode([9u8; 8]), "Type": 1, "Frames": 2.0, "AnimationExpression": 1}],
        })
    }

    #[test]
    fn client_skin_round_trip_sizes() {
        let img = vec![7u8; 64 * 64 * 4];
        let cd = client_data(&img);
        let skin = Skin::from_client_data(&cd).expect("valid skin");
        assert!(skin.slim);
        assert!(skin.cape.is_none(), "a cape of the wrong size is dropped");
        assert!(skin.encode().len() > img.len());
        // A bad image size is refused rather than sent on.
        let mut bad = cd.clone();
        bad["SkinImageWidth"] = 32.into();
        assert!(Skin::from_client_data(&bad).is_none());
        assert!(default_skin().len() > 64 * 64 * 4);
        assert_eq!(argb("#ffb37b62"), [0x62, 0x7b, 0xb3, 0xff]);
    }

    /// What `encode` writes, `read` understands (the PlayerSkin packet carries the same
    /// structure), and nothing is left over.
    #[test]
    fn wire_round_trip() {
        let img = vec![7u8; 64 * 64 * 4];
        let mut skin = Skin::from_client_data(&client_data(&img)).unwrap();
        skin.cape = Image::from_rgba(64, 32, &vec![3u8; 64 * 32 * 4]);
        skin.cape_id = "cape".into();
        let wire = skin.encode();
        let mut r = Reader::new(&wire);
        let back = Skin::read(&mut r).unwrap();
        assert_eq!(r.remaining(), 0);
        assert_eq!(back, skin);
        // The face animation is what the Java conversion draws over the head.
        assert_eq!(back.java_source().face.map(|f| (f.w, f.h)), Some((2, 1)));
        // Cut short, it is refused instead of read past the end.
        assert!(Skin::read(&mut Reader::new(&wire[..wire.len() - 3])).is_err());
    }

    #[test]
    fn java_skins_use_the_standard_models() {
        let img = Image::from_rgba(64, 64, &vec![5u8; 64 * 64 * 4]).unwrap();
        let cape = Image::from_rgba(64, 32, &vec![6u8; 64 * 32 * 4]).unwrap();
        let skin = Skin::from_java(&img, true, Some(&cape), "flint-java-abc");
        assert_eq!(skin.patch, SLIM_PATCH.as_bytes());
        let back = Skin::read(&mut Reader::new(&skin.encode())).unwrap();
        assert!(back.slim && back.premium && back.cape_on_classic);
        assert_eq!(back.cape.as_ref(), Some(&cape));
        assert_eq!(back.full_id, "flint-java-abc");
        // The models sent along are the two the patches name, and the cape.
        let g: Value = serde_json::from_slice(&back.geometry).unwrap();
        let names: Vec<&str> = g["minecraft:geometry"].as_array().unwrap().iter().filter_map(|e| e["description"]["identifier"].as_str()).collect();
        assert_eq!(names, ["geometry.cape", "geometry.humanoid.custom", "geometry.humanoid.customSlim"]);
        // A Java skin turned into a Bedrock one and back is the same skin.
        let java = crate::skin::flatten::to_java(&back.java_source()).unwrap();
        assert!(java.slim);
        assert_eq!(java.image, crate::skin::image::java_skin(&img).unwrap());
    }
}
