//! Player skins for Bedrock viewers.
//!
//! A Bedrock player's skin arrives in its login (the client data JWT), or in a PlayerSkin
//! packet when the player changes it while playing. It is checked, encoded in the PlayerList
//! wire format and compressed once ([`SkinData`]), and the same bytes are then sent to every
//! Bedrock client that sees the player. A Java player's skin is turned into the same format (`from_java`);
//! players with no skin at all get a built-in one.

use crate::link::wire;
use crate::net::buf::{DecodeError, DResult, Put, Reader};
use crate::net::deflate::{Deflater, inflate};
use crate::skin::flatten::Source;
use crate::skin::image::Image;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::sync::{Arc, LazyLock};
use uuid::Uuid;

/// Largest image accepted for a skin, cape or animation (persona skins are up to 256×256).
const MAX_IMAGE_BYTES: usize = 512 * 512 * 4;
const MAX_ANIMATIONS: usize = 8;
const MAX_BLOB: usize = 1 << 20;
/// A character creator model with many parts is a long text; the client sends it at login.
const MAX_GEOMETRY: usize = 4 << 20;
const MAX_PIECES: usize = 64;
/// All of a skin together: everybody who sees the player is sent it.
const MAX_ENCODED: usize = 6 << 20;

const WIDE_PATCH: &str = r#"{"geometry":{"default":"geometry.humanoid.custom"}}"#;
const SLIM_PATCH: &str = r#"{"geometry":{"default":"geometry.humanoid.customSlim"}}"#;
/// The standard player models (wide and slim arms) and the cape, for skins that come without
/// a model of their own: Java skins and the built-in one.
const PLAYER_GEOMETRY: &str = include_str!("../assets/bedrock_player_geometry.json");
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
    /// What a character creator skin is made of. Other players' games want these along with
    /// the picture, so they are passed on as the client gave them.
    pub pieces: Vec<Piece>,
    pub tints: Vec<Tint>,
    pub premium: bool,
    pub persona: bool,
    pub cape_on_classic: bool,
    pub primary_user: bool,
    pub profile_hash: String,
}

/// One part of a character creator skin (hair, eyes, a shirt...).
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub id: String,
    /// Index into `PIECE_TYPES`.
    pub kind: u32,
    /// The pack's UUID, as the wire has it.
    pub pack: [u8; 16],
    pub default: bool,
    pub product: String,
}

/// The colours of one kind of piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Tint {
    /// The piece type as the wire names it ("eyes", "facialhair").
    pub kind: String,
    /// Four colours, each in wire order.
    pub colours: [[u8; 4]; 4],
}

/// Piece types in wire order, by the name the login uses after "persona_".
const PIECE_TYPES: [&str; 29] = [
    "unknown", "skeleton", "body", "skin", "bottom", "feet", "dress", "top", "high_pants", "hand", "outerwear", "facial_hair", "mouth", "eyes", "hair", "hood", "back", "face_accessory", "head",
    "legs", "left_leg", "right_leg", "arms", "left_arm", "right_arm", "capes", "classic_skin", "emote", "unsupported",
];

/// A login's piece type ("persona_facial_hair") as its wire number.
fn piece_type(login: &str) -> Option<u32> {
    let name = login.strip_prefix("persona_").unwrap_or(login);
    PIECE_TYPES.iter().position(|t| *t == name).filter(|i| *i != 0 && *i != PIECE_TYPES.len() - 1).map(|i| i as u32)
}

/// A login's piece type as the name tints use on the wire: without "persona_" and, for most,
/// without underscores ("facialhair"; "high_pants" keeps its own).
fn tint_type(login: &str) -> Option<String> {
    let kind = piece_type(login)?;
    Some(match PIECE_TYPES[kind as usize] {
        "hand" => "hands".to_string(),
        "high_pants" => "high_pants".to_string(),
        name => name.replace('_', ""),
    })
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
        // A skin whose model is refused would be drawn on the wrong model, so the whole skin
        // is refused with it.
        let mut geometry = match cd["SkinGeometryData"].as_str() {
            Some(g) if g.len() > MAX_GEOMETRY * 4 / 3 + 4 => return None,
            Some(g) => STANDARD.decode(g).ok()?,
            None => Vec::new(),
        };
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
        let text = |v: &Value| v.as_str().filter(|s| s.len() <= 256).unwrap_or("").to_string();
        let pieces = cd["PersonaPieces"]
            .as_array()
            .map(|a| {
                a.iter()
                    .take(MAX_PIECES)
                    .filter_map(|p| {
                        Some(Piece {
                            id: text(&p["PieceId"]),
                            kind: piece_type(p["PieceType"].as_str()?)?,
                            pack: wire_uuid(&p["PackId"].as_str().and_then(|u| Uuid::parse_str(u).ok()).unwrap_or_default()),
                            default: p["IsDefault"].as_bool().unwrap_or(false),
                            product: text(&p["ProductId"]),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let tints = cd["PieceTintColors"]
            .as_array()
            .map(|a| {
                a.iter()
                    .take(MAX_PIECES)
                    .filter_map(|t| {
                        let mut colours = [[0u8; 4]; 4];
                        for (c, v) in colours.iter_mut().zip(t["Colors"].as_array()?) {
                            *c = tint(v.as_str().unwrap_or(""));
                        }
                        Some(Tint { kind: tint_type(t["PieceType"].as_str()?)?, colours })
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
            pieces,
            tints,
            premium: cd["PremiumSkin"].as_bool().unwrap_or(false),
            persona: cd["PersonaSkin"].as_bool().unwrap_or(false),
            cape_on_classic: cd["CapeOnClassicSkin"].as_bool().unwrap_or(false),
            primary_user: true,
            profile_hash: short("ProfileHash"),
        })
    }

    /// One line for the log about what kind of skin this is.
    pub fn describe(&self) -> String {
        let kind = match (self.persona, self.premium) {
            (true, _) => "character creator",
            (false, true) => "marketplace",
            (false, false) => "classic",
        };
        format!("{kind} skin, {}x{}, model {} bytes, {} pieces, {} animations", self.image.w, self.image.h, self.geometry.len(), self.pieces.len(), self.animations.len())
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
            pieces: Vec::new(),
            tints: Vec::new(),
            premium: true,
            persona: false,
            cape_on_classic: cape.is_some(),
            primary_user: false,
            profile_hash: String::new(),
        }
    }

    /// A skin from the wire (the PlayerSkin packet a client sends when its player picks
    /// another skin). The persona piece lists are read and dropped, as they are for a login.
    pub fn read(r: &mut Reader) -> DResult<Skin> {
        Self::parse(r).map(|(skin, _)| skin)
    }

    /// `read`, which also says how many bytes were left when the override flag came up.
    fn parse(r: &mut Reader) -> DResult<(Skin, usize)> {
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
        let mut geometry = blob(r, MAX_GEOMETRY)?.to_vec();
        if geometry.is_empty() {
            geometry = b"{}".to_vec();
        }
        let engine = blob(r, 64)?.to_vec();
        let animation_data = blob(r, MAX_BLOB)?.to_vec();
        let cape_id = r.str(256)?.to_string();
        let full_id = r.str(256)?.to_string();
        let slim = r.u8()? == 0;
        let colour: [u8; 4] = r.take(4)?.try_into().map_err(|_| DecodeError("skin colour"))?;
        let n = r.uvar()? as usize;
        if n > 256 {
            return Err(DecodeError("too many persona pieces"));
        }
        let mut pieces = Vec::new();
        for _ in 0..n {
            let id = r.str(256)?.to_string();
            let kind = r.u32_le()?;
            let pack: [u8; 16] = r.take(16)?.try_into().map_err(|_| DecodeError("pack id"))?;
            let default = r.bool()?;
            let product = r.str(256)?.to_string();
            if pieces.len() < MAX_PIECES && (kind as usize) < PIECE_TYPES.len() {
                pieces.push(Piece { id, kind, pack, default, product });
            }
        }
        let n = r.uvar()? as usize;
        if n > 256 {
            return Err(DecodeError("too many persona tints"));
        }
        let mut tints = Vec::new();
        for _ in 0..n {
            let kind = r.str(64)?.to_string();
            let mut colours = [[0u8; 4]; 4];
            for c in &mut colours {
                *c = r.take(4)?.try_into().map_err(|_| DecodeError("tint colour"))?;
            }
            if tints.len() < MAX_PIECES {
                tints.push(Tint { kind, colours });
            }
        }
        let (premium, persona, cape_on_classic) = (r.bool()?, r.bool()?, r.bool()?);
        let primary_user = r.bool()?;
        let flag_at = r.remaining();
        r.bool()?; // override appearance: ours to decide, see `encode` and `own_view`
        r.str(8)?; // trusted
        let profile_hash = r.str(256)?.to_string();
        Ok((Skin {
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
            pieces,
            tints,
            premium,
            persona,
            cape_on_classic,
            primary_user,
            profile_hash,
        }, flag_at))
    }

    /// The skin as every other player is sent it, unless it is far larger than any the game
    /// makes: then others see the built-in one.
    pub fn encoded(&self) -> Option<SkinData> {
        Some(self.encode()).filter(|e| e.len() <= MAX_ENCODED).map(|e| SkinData::new(&e))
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
        out.uvar(self.pieces.len() as u32);
        for p in &self.pieces {
            out.str(&p.id);
            out.u32_le(p.kind);
            out.bytes(&p.pack);
            out.bool(p.default);
            out.str(&p.product);
        }
        out.uvar(self.tints.len() as u32);
        for t in &self.tints {
            out.str(&t.kind);
            for c in &t.colours {
                out.bytes(c);
            }
        }
        out.bool(self.premium);
        out.bool(self.persona);
        out.bool(self.cape_on_classic);
        out.bool(self.primary_user);
        // Override appearance: a viewer draws this skin on the player. `own_view` clears it
        // for the copy the player gets of their own skin.
        out.bool(true);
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

/// An encoded skin (PlayerList wire format), compressed.
///
/// A character creator's skin is some 350 KB, and with 100 players everybody is sent 100 of
/// them. So it is compressed once, into deflate blocks that can stand anywhere in a stream
/// (`Deflater::part`), and lies in memory only like that: the batches of all who see the player
/// are put together around these bytes, and none of them holds a copy (`link::Piece`).
#[derive(Clone)]
pub struct SkinData(Arc<Pressed>);

#[derive(serde::Serialize, serde::Deserialize)]
struct Pressed {
    /// The skin up to the mark that tells a game to show it, compressed.
    pressed: Arc<[u8]>,
    /// How long that is when it is not.
    len: usize,
    /// The mark and what follows it, as it is (a few bytes).
    rest: Box<[u8]>,
}

impl SkinData {
    /// Hard enough: it is done once, for everybody who will ever see it.
    const LEVEL: u32 = 6;

    pub fn new(encoded: &[u8]) -> SkinData {
        let left = Skin::parse(&mut Reader::new(encoded)).map_or(0, |(_, left)| left);
        let (skin, rest) = encoded.split_at(encoded.len().saturating_sub(left));
        let mut pressed = Vec::new();
        if !skin.is_empty() {
            // (A compressor of its own: kept, it would take 300 KB on every thread, for a few logins.)
            Deflater::new(Self::LEVEL).part(skin, &mut pressed);
        }
        SkinData(Arc::new(Pressed { pressed: pressed.into(), len: skin.len(), rest: rest.into() }))
    }

    /// The deflate blocks that say the skin, but for its [`SkinData::rest`].
    pub fn pressed(&self) -> &[u8] {
        &self.0.pressed
    }

    pub fn rest(&self) -> &[u8] {
        &self.0.rest
    }

    /// How many bytes the skin takes in a packet.
    pub fn len(&self) -> usize {
        self.0.len + self.0.rest.len()
    }

    /// The skin as it was encoded.
    pub fn encoded(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len());
        if self.0.len > 0 && !inflate(false, self.pressed(), &mut out, self.0.len) {
            log::error!("a skin cannot be read back");
        }
        out.extend_from_slice(self.rest());
        out
    }

    /// The skin as its owner gets it back in their own player list entry: the same skin,
    /// marked not to replace the one their game has equipped. The game knows its own skin best
    /// (a character creator or marketplace skin is more than the picture and model sent to the
    /// server), and with the mark set it would draw what the server sent over it.
    pub fn own_view(&self) -> Option<SkinData> {
        let mut rest = self.0.rest.clone();
        *rest.first_mut()? = 0;
        Some(SkinData(Arc::new(Pressed { pressed: self.0.pressed.clone(), len: self.0.len, rest })))
    }
}

impl PartialEq for SkinData {
    fn eq(&self, other: &SkinData) -> bool {
        let (a, b) = (&*self.0, &*other.0);
        // (The same skin always comes out as the same bytes.)
        a.len == b.len && a.rest == b.rest && (Arc::ptr_eq(&a.pressed, &b.pressed) || a.pressed == b.pressed)
    }
}

impl std::fmt::Debug for SkinData {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "SkinData({} bytes, {} compressed)", self.len(), self.pressed().len())
    }
}

/// Saved and handed on as it was encoded; to another machine of this world as it is, and only once.
impl serde::Serialize for SkinData {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if wire::linked() { wire::once::serialize(&self.0, s) } else { self.encoded().serialize(s) }
    }
}

impl<'de> serde::Deserialize<'de> for SkinData {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<SkinData, D::Error> {
        if wire::linked() { wire::once::deserialize(d).map(SkinData) } else { Ok(SkinData::new(&Vec::<u8>::deserialize(d)?)) }
    }
}

/// An encoded skin (PlayerList wire format) as a Java skin, if it can be one.
pub fn java_form(encoded: &[u8]) -> Option<crate::skin::flatten::JavaSkin> {
    let skin = Skin::read(&mut Reader::new(encoded)).ok()?;
    crate::skin::flatten::to_java(&skin.java_source())
}

/// The colours of an encoded skin's clothes, if its picture is laid out in a way of its own, as a
/// character creator's is.
pub fn plain(encoded: &[u8]) -> Option<crate::plugin::own_body::Plain> {
    let skin = Skin::read(&mut Reader::new(encoded)).ok()?;
    let source = skin.java_source();
    if !skin.persona && crate::skin::flatten::is_laid_out(&source) {
        return None;
    }
    let java = crate::skin::flatten::to_java(&source);
    Some(java.as_ref().map(crate::plugin::own_body::Plain::of).unwrap_or_default())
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
pub fn default_skin() -> &'static SkinData {
    static SKIN: LazyLock<SkinData> = LazyLock::new(|| {
        let img = Image::from_rgba(64, 64, &default_image()).expect("64x64");
        SkinData::new(&Skin::from_java(&img, false, None, "flint-default-skin").encode())
    });
    &SKIN
}

fn wire_uuid(u: &Uuid) -> [u8; 16] {
    let mut out = Vec::with_capacity(16);
    super::packets::BedrockPut::b_uuid(&mut out, u);
    out.try_into().unwrap_or_default()
}

/// A piece's tint colour: "#AARRGGBB", or "#0" for none, in the same wire order.
fn tint(s: &str) -> [u8; 4] {
    let hex = s.trim_start_matches('#');
    if hex.len() == 6 || hex.len() == 8 { argb(s) } else { [0; 4] }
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
        assert!(default_skin().pressed().len() < 4096);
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

    fn persona_data(img: &[u8]) -> Value {
        let mut cd = client_data(img);
        cd["PersonaSkin"] = true.into();
        cd["PersonaPieces"] = serde_json::json!([
            {"IsDefault": true, "PackId": "c18e65aa-7b21-4637-9b63-8ad63622ef01", "PieceId": "8f96d1f8", "PieceType": "persona_skin", "ProductId": ""},
            {"IsDefault": false, "PackId": "0948e089-6f9c-40c1-886b-cd37add03f69", "PieceId": "a2c4a9d6", "PieceType": "persona_facial_hair", "ProductId": "3d0ae4bb"},
            {"IsDefault": false, "PackId": "nonsense", "PieceId": "x", "PieceType": "persona_hand", "ProductId": ""},
            {"IsDefault": false, "PackId": "", "PieceId": "y", "PieceType": "made_up", "ProductId": ""},
        ]);
        cd["PieceTintColors"] = serde_json::json!([
            {"PieceType": "persona_eyes", "Colors": ["#ffa12722", "#ff2f1f0f", "#ff3aafd9", "#0"]},
            {"PieceType": "persona_facial_hair", "Colors": ["#ff2f1f0f", "#0", "#0", "#0"]},
            {"PieceType": "persona_high_pants", "Colors": ["#0", "#0", "#0", "#0"]},
        ]);
        cd
    }

    /// A character creator skin keeps its pieces and colours on the way to other players.
    #[test]
    fn persona_pieces_are_passed_on() {
        let img = vec![7u8; 64 * 64 * 4];
        let skin = Skin::from_client_data(&persona_data(&img)).unwrap();
        assert!(skin.persona && skin.primary_user);
        // Piece types go out as numbers, in the game's order; an unknown one is left out.
        assert_eq!(skin.pieces.iter().map(|p| p.kind).collect::<Vec<_>>(), [3, 11, 9]);
        assert_eq!((skin.pieces[0].default, skin.pieces[1].default), (true, false));
        assert_eq!(skin.pieces[1].product, "3d0ae4bb");
        // Pack ids are in Bedrock's UUID byte order; one that is no UUID becomes the nil one.
        assert_eq!(skin.pieces[0].pack, [0x37, 0x46, 0x21, 0x7b, 0xaa, 0x65, 0x8e, 0xc1, 0x01, 0xef, 0x22, 0x36, 0xd6, 0x8a, 0x63, 0x9b]);
        assert_eq!(skin.pieces[2].pack, [0; 16]);
        // Tints are named the wire's way and keep their four colours ("#0" is none).
        assert_eq!(skin.tints.iter().map(|t| t.kind.as_str()).collect::<Vec<_>>(), ["eyes", "facialhair", "high_pants"]);
        assert_eq!(skin.tints[0].colours, [[0x22, 0x27, 0xa1, 0xff], [0x0f, 0x1f, 0x2f, 0xff], [0xd9, 0xaf, 0x3a, 0xff], [0; 4]]);
        assert_eq!((tint_type("persona_hand").as_deref(), tint_type("persona_left_leg").as_deref(), tint_type("persona_classic_skin").as_deref()), (Some("hands"), Some("leftleg"), Some("classicskin")));
        assert!(skin.describe().starts_with("character creator skin, 64x64"));

        let wire = skin.encode();
        let mut r = Reader::new(&wire);
        assert_eq!(Skin::read(&mut r).unwrap(), skin);
        assert_eq!(r.remaining(), 0);
    }

    /// The copy a player gets of their own skin differs in one flag only: it does not
    /// replace the skin their game has equipped.
    #[test]
    fn own_view_leaves_the_equipped_skin_alone() {
        let img = vec![7u8; 64 * 64 * 4];
        for skin in [Skin::from_client_data(&persona_data(&img)).unwrap(), Skin::from_client_data(&client_data(&img)).unwrap()] {
            let mut skin = skin;
            skin.id = "fixed".into(); // else every encoding gets a fresh id
            skin.profile_hash = "hash".into();
            let wire = skin.encode();
            let data = SkinData::new(&wire);
            assert_eq!((data.len(), data.encoded()), (wire.len(), wire.to_vec()));
            let own = data.own_view().unwrap().encoded();
            let changed: Vec<usize> = (0..wire.len()).filter(|&i| wire[i] != own[i]).collect();
            assert_eq!((own.len(), changed.len()), (wire.len(), 1));
            // The flag sits right before the trusted mark and the profile hash.
            let at = changed[0];
            assert_eq!((wire[at], own[at]), (1, 0));
            assert_eq!(&wire[at + 1..], b"\x04True\x04hash");
            assert_eq!(Skin::read(&mut Reader::new(&own)).unwrap(), Skin::read(&mut Reader::new(&wire)).unwrap());
        }
        assert!(default_skin().own_view().is_some());
        let none = SkinData::new(b"not a skin");
        assert!(none.own_view().is_none());
        assert_eq!(none.encoded(), b"not a skin");
    }

    /// A character creator model is a long text: it is taken whole, and a skin whose model
    /// is too long is refused rather than shown on the wrong model.
    #[test]
    fn long_models() {
        let img = vec![7u8; 64 * 64 * 4];
        let mut cd = client_data(&img);
        let model = format!("{{\"pad\":\"{}\"}}", "x".repeat(2 << 20));
        cd["SkinGeometryData"] = STANDARD.encode(&model).into();
        let skin = Skin::from_client_data(&cd).expect("a 2 MiB model is fine");
        assert_eq!(skin.geometry.len(), model.len());
        assert_eq!(Skin::read(&mut Reader::new(&skin.encode())).unwrap().geometry.len(), model.len());
        cd["SkinGeometryData"] = STANDARD.encode("x".repeat((4 << 20) + 1024)).into();
        assert!(Skin::from_client_data(&cd).is_none());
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
