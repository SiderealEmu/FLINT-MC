//! A Bedrock skin as a Java client can show it: one 64×64 image in the Java layout.
//!
//! A Bedrock skin is an image plus a model ("geometry"): which box of the body takes which
//! part of the image. Classic skins use the standard model, whose layout is the Java one.
//! Character creator ("persona") and marketplace skins bring their own model, often on a
//! larger image; for those each standard body part's texture is found through the model and
//! copied to where Java expects it. Parts a Java player does not have (tails, wings, big
//! hair) are lost.

use super::image::{Image, java_skin};
use serde_json::Value;

/// What a Bedrock client says about its skin.
pub struct Source<'a> {
    pub image: &'a Image,
    /// `SkinResourcePatch`: JSON naming the geometry (`{"geometry":{"default":"…"}}`).
    pub patch: &'a [u8],
    /// `SkinGeometryData`: the model's JSON (empty or `null` for the built-in ones).
    pub geometry: &'a [u8],
    /// The client's `ArmSize` is "slim".
    pub slim: bool,
    /// The character creator's animated face (animation type 1), drawn over the head.
    pub face: Option<&'a Image>,
}

/// A skin in the Java layout and whether it is for the slim-armed model.
#[derive(Debug, PartialEq, Eq)]
pub struct JavaSkin {
    pub image: Image,
    pub slim: bool,
}

/// Where each body part lies in the Java layout: (bone, u, v, width, height, depth).
const PARTS: [(&str, u32, u32, u32, u32, u32); 12] = [
    ("head", 0, 0, 8, 8, 8),
    ("hat", 32, 0, 8, 8, 8),
    ("body", 16, 16, 8, 12, 4),
    ("jacket", 16, 32, 8, 12, 4),
    ("rightarm", 40, 16, 4, 12, 4),
    ("rightsleeve", 40, 32, 4, 12, 4),
    ("leftarm", 32, 48, 4, 12, 4),
    ("leftsleeve", 48, 48, 4, 12, 4),
    ("rightleg", 0, 16, 4, 12, 4),
    ("rightpants", 0, 32, 4, 12, 4),
    ("leftleg", 16, 48, 4, 12, 4),
    ("leftpants", 0, 48, 4, 12, 4),
];

/// The six faces of a box in box-UV order: outer side, front, inner side, back, top, bottom,
/// each (x, y, w, h) for a box at (u, v) of the given size.
fn faces(u: u32, v: u32, w: u32, h: u32, d: u32) -> [[u32; 4]; 6] {
    [[u, v + d, d, h], [u + d, v + d, w, h], [u + d + w, v + d, d, h], [u + 2 * d + w, v + d, w, h], [u + d, v, w, d], [u + d + w, v, w, d]]
}

pub fn to_java(src: &Source) -> Option<JavaSkin> {
    let patch: Value = serde_json::from_slice(src.patch).unwrap_or(Value::Null);
    let name = patch["geometry"]["default"].as_str().unwrap_or("geometry.humanoid.custom");
    let mut slim = src.slim || name.to_ascii_lowercase().ends_with("slim");

    // The standard reading of the image: right for classic skins, and the starting point
    // for the others (parts their model does not describe stay as the image has them).
    let standard = standard(src.image);
    let geometry: Value = serde_json::from_slice(src.geometry).unwrap_or(Value::Null);
    let model = find_model(&geometry, name);
    let builtin = matches!(name, "geometry.humanoid.custom" | "geometry.humanoid.customSlim" | "geometry.humanoid");
    let Some((bones, tex_w, tex_h)) = model else {
        // No model sent: only the built-in ones can be drawn.
        return standard.filter(|_| builtin || geometry.is_null()).map(|image| JavaSkin { image, slim });
    };
    // Geometry coordinates are in texture units; the image may be a whole multiple larger.
    let scale = (src.image.w / tex_w.max(1)).max(1);
    if tex_w == 0 || tex_h == 0 || tex_w * scale != src.image.w || tex_h * scale > src.image.h {
        return standard.map(|image| JavaSkin { image, slim });
    }
    let arm = bones.iter().find(|b| bone_name(b) == "rightarm").or_else(|| bones.iter().find(|b| bone_name(b) == "leftarm"));
    if let Some(w) = arm.and_then(|b| b["cubes"][0]["size"][0].as_f64()) {
        slim = w.ceil() as u32 == 3;
    }

    let mut out = standard.clone().unwrap_or_else(|| Image::new(64, 64));
    let mut drawn = 0;
    for bone in bones {
        drawn += draw_bone(&mut out, src.image, bone, scale, slim, None) as u32;
    }
    if drawn == 0 && standard.is_none() {
        return None;
    }
    // The animated face of a character creator skin: its own small image and model, of
    // which only the head is taken.
    if let (Some(face), Some(face_name)) = (src.face, patch["geometry"]["animated_face"].as_str()) {
        if let Some((bones, fw, _)) = find_model(&geometry, face_name) {
            let scale = (face.w / fw.max(1)).max(1);
            for bone in bones {
                draw_bone(&mut out, face, bone, scale, slim, Some(&["head", "hat"]));
            }
        }
    }
    let image = java_skin(&out)?;
    Some(JavaSkin { image, slim })
}

/// Whether the body and the legs of a skin are where classic skins of today have them.
pub fn is_laid_out(src: &Source) -> bool {
    let (Some(plain), Some(drawn)) = (standard(src.image).filter(|_| src.image.w == src.image.h), to_java(src)) else { return false };
    let parts = PARTS.iter().filter(|p| ["body", "jacket", "rightleg", "leftleg", "rightpants", "leftpants"].contains(&p.0));
    parts.flat_map(|&(_, u, v, w, h, d)| faces(u, v, w, h, d)).all(|[x, y, w, h]| (y..y + h).all(|y| (x..x + w).all(|x| plain.get(x, y) == drawn.image.get(x, y))))
}

/// The image read as a standard skin: 64×64 or old 64×32, or twice that size (128×128
/// classic skins exist on Bedrock), brought down to Java's size.
fn standard(img: &Image) -> Option<Image> {
    match (img.w, img.h) {
        (64, 64) | (64, 32) => java_skin(img),
        (128, 128) | (128, 64) => java_skin(&img.scaled(64, img.h / 2)),
        _ => None,
    }
}

fn bone_name(bone: &Value) -> String {
    bone["name"].as_str().unwrap_or("").to_ascii_lowercase()
}

/// The named model's bones and texture size, in either geometry format: the old one
/// (`{"geometry.name": {"texturewidth", "bones"}}`, the key may carry `:parent`) or the
/// current one (`{"minecraft:geometry": [{"description": {"identifier", …}, "bones"}]}`).
fn find_model<'a>(geometry: &'a Value, name: &str) -> Option<(&'a Vec<Value>, u32, u32)> {
    let dim = |v: &Value| v.as_f64().filter(|d| (1.0..=4096.0).contains(d)).map(|d| d as u32);
    if let Some(list) = geometry["minecraft:geometry"].as_array() {
        let entry = list.iter().find(|e| e["description"]["identifier"].as_str() == Some(name))?;
        let d = &entry["description"];
        return Some((entry["bones"].as_array()?, dim(&d["texture_width"])?, dim(&d["texture_height"])?));
    }
    let (_, entry) = geometry.as_object()?.iter().find(|(k, _)| k.split(':').next() == Some(name))?;
    Some((entry["bones"].as_array()?, dim(&entry["texturewidth"])?, dim(&entry["textureheight"])?))
}

/// Copy one bone's texture to its place in the Java layout. False when the bone is not a
/// standard body part or has nothing to copy.
fn draw_bone(out: &mut Image, img: &Image, bone: &Value, scale: u32, slim: bool, only: Option<&[&str]>) -> bool {
    let name = bone_name(bone);
    if only.is_some_and(|o| !o.contains(&name.as_str())) {
        return false;
    }
    let Some(&(_, u, v, w, h, d)) = PARTS.iter().find(|p| p.0 == name) else { return false };
    // Slim arms are three wide.
    let w = if slim && (name.ends_with("arm") || name.ends_with("sleeve")) { 3 } else { w };
    let target = faces(u, v, w, h, d);
    let overlay = only.is_some();

    if let Some(cube) = bone["cubes"].as_array().and_then(|c| c.first()) {
        let mirror = cube["mirror"].as_bool().or(bone["mirror"].as_bool()).unwrap_or(false);
        let source: [Option<([u32; 4], bool)>; 6] = match &cube["uv"] {
            // Box UV: one corner, the faces follow from the cube's size.
            Value::Array(uv) => {
                let (Some(su), Some(sv)) = (uv.first().and_then(num), uv.get(1).and_then(num)) else { return false };
                let size = &cube["size"];
                let (Some(sw), Some(sh), Some(sd)) = (num(&size[0]), num(&size[1]), num(&size[2])) else { return false };
                let mut f = faces(su * scale, sv * scale, sw * scale, sh * scale, sd * scale).map(|r| Some((r, mirror)));
                if mirror {
                    f.swap(0, 2);
                }
                f
            }
            // Per-face UV: each face says where it is; a negative size means mirrored.
            Value::Object(per) => ["east", "north", "west", "south", "up", "down"].map(|side| {
                let f = per.get(side)?;
                let (x, y) = (f["uv"][0].as_f64()?, f["uv"][1].as_f64()?);
                let (sx, sy) = (f["uv_size"][0].as_f64()?, f["uv_size"][1].as_f64()?);
                let (x0, flip) = if sx < 0.0 { (x + sx, true) } else { (x, false) };
                let y0 = if sy < 0.0 { y + sy } else { y };
                if x0 < 0.0 || y0 < 0.0 {
                    return None;
                }
                let s = scale as f64;
                Some(([(x0 * s) as u32, (y0 * s) as u32, (sx.abs() * s).round() as u32, (sy.abs() * s).round() as u32], flip))
            }),
            _ => return false,
        };
        let mut any = false;
        for (from, to) in source.into_iter().zip(target) {
            if let Some((from, flip)) = from {
                any |= copy(out, img, from, to, flip, overlay);
            }
        }
        return any;
    }

    // A mesh instead of boxes (character creator parts): its texture is the rectangle its
    // UV coordinates span, laid out like a box's.
    let mesh = &bone["poly_mesh"];
    let Some(uvs) = mesh["uvs"].as_array().filter(|u| !u.is_empty()) else { return false };
    let normalized = mesh["normalized_uvs"].as_bool().unwrap_or(false);
    let (iw, ih) = (img.w as f64, img.h as f64);
    let (mut u0, mut u1, mut v0, mut v1) = (f64::MAX, 0f64, f64::MAX, 0f64);
    for uv in uvs {
        let (Some(mut a), Some(mut b)) = (uv[0].as_f64(), uv[1].as_f64()) else { return false };
        if normalized {
            a *= iw;
            b *= ih;
        } else {
            a *= scale as f64;
            b *= scale as f64;
        }
        if !(0.0..=iw).contains(&a) || !(0.0..=ih).contains(&b) {
            return false;
        }
        (u0, u1, v0, v1) = (u0.min(a), u1.max(a), v0.min(b), v1.max(b));
    }
    // Mesh V coordinates count from the bottom of the image.
    let from = [u0.floor() as u32, (ih - v1).floor() as u32, (u1 - u0) as u32, (v1 - v0) as u32];
    copy(out, img, from, [u, v, 2 * (w + d), d + h], false, overlay)
}

fn num(v: &Value) -> Option<u32> {
    v.as_f64().filter(|d| (0.0..=4096.0).contains(d)).map(|d| d.round() as u32)
}

/// Copy a rectangle of the Bedrock image to a rectangle of the Java skin. As an overlay
/// only the pixels that are not transparent are taken.
fn copy(out: &mut Image, img: &Image, from: [u32; 4], to: [u32; 4], flip: bool, overlay: bool) -> bool {
    let [sx, sy, sw, sh] = from;
    if sw == 0 || sh == 0 || sx + sw > img.w || sy + sh > img.h {
        return false;
    }
    if !overlay {
        out.blit(img, from, to, flip);
        return true;
    }
    let mut part = Image::new(to[2], to[3]);
    part.blit(img, from, [0, 0, to[2], to[3]], flip);
    for y in 0..to[3] {
        for x in 0..to[2] {
            let p = part.get(x, y);
            if p[3] >= 128 {
                out.set(to[0] + x, to[1] + y, [p[0], p[1], p[2], 0xff]);
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUSTOM: &[u8] = br#"{"geometry":{"default":"geometry.humanoid.custom"}}"#;
    const SLIM: &[u8] = br#"{"geometry":{"default":"geometry.humanoid.customSlim"}}"#;

    /// Every pixel distinct (within 64×64), alpha opaque.
    fn pattern(w: u32, h: u32, salt: u8) -> Image {
        let mut img = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                img.set(x, y, [x as u8, y as u8, salt, 0xff]);
            }
        }
        img
    }

    fn src<'a>(image: &'a Image, patch: &'a [u8], geometry: &'a [u8]) -> Source<'a> {
        Source { image, patch, geometry, slim: false, face: None }
    }

    #[test]
    fn classic_skins_pass_through() {
        let img = pattern(64, 64, 1);
        let out = to_java(&src(&img, CUSTOM, b"null\n")).unwrap();
        assert!(!out.slim);
        assert_eq!(out.image, java_skin(&img).unwrap());
        let out = to_java(&src(&img, SLIM, b"")).unwrap();
        assert!(out.slim);
        // ArmSize alone also makes it slim.
        assert!(to_java(&Source { slim: true, ..src(&img, CUSTOM, b"null") }).unwrap().slim);
        // Old 64×32 skins get their left limbs.
        let old = pattern(64, 32, 2);
        assert_eq!(to_java(&src(&old, CUSTOM, b"null")).unwrap().image, java_skin(&old).unwrap());
    }

    #[test]
    fn double_size_classic_skins_are_scaled_down() {
        let big = pattern(128, 128, 3);
        let out = to_java(&src(&big, CUSTOM, b"null")).unwrap();
        assert_eq!((out.image.w, out.image.h), (64, 64));
        assert_eq!(out.image.get(10, 20), big.get(21, 41));
    }

    #[test]
    fn unknown_models_without_data_are_refused() {
        let odd = pattern(256, 256, 4);
        assert!(to_java(&src(&odd, br#"{"geometry":{"default":"geometry.dragon"}}"#, b"null")).is_none());
        // A standard-sized image with a model that was not sent cannot be trusted either.
        let img = pattern(64, 64, 4);
        assert!(to_java(&src(&img, br#"{"geometry":{"default":"geometry.dragon"}}"#, b"{}")).is_none());
    }

    /// A character creator style skin: a 128×128 image whose model puts the head and the
    /// right arm somewhere else than the standard layout does.
    #[test]
    fn custom_models_are_remapped_to_the_java_layout() {
        let geometry = serde_json::json!({
            "format_version": "1.14.0",
            "minecraft:geometry": [{
                "description": {"identifier": "geometry.persona", "texture_width": 128, "texture_height": 128},
                "bones": [
                    {"name": "head", "cubes": [{"origin": [-4, 24, -4], "size": [8, 8, 8], "uv": [64, 64]}]},
                    {"name": "rightArm", "cubes": [{"origin": [-7, 12, -2], "size": [3, 12, 4], "uv": [0, 100]}]},
                    {"name": "tail", "cubes": [{"origin": [0, 0, 0], "size": [2, 2, 8], "uv": [100, 0]}]},
                    {"name": "body"}
                ]
            }]
        });
        let geometry = serde_json::to_vec(&geometry).unwrap();
        let img = pattern(128, 128, 5);
        let patch = br#"{"geometry":{"default":"geometry.persona"}}"#;
        let out = to_java(&src(&img, patch, &geometry)).unwrap();
        assert!(out.slim, "three wide arms");
        // The head's front face: source (64+8, 64+8), target (8, 8).
        assert_eq!(out.image.get(8, 8), img.get(72, 72));
        assert_eq!(out.image.get(15, 15), img.get(79, 79));
        // The head's top: source (72, 64), target (8, 0).
        assert_eq!(out.image.get(8, 0), img.get(72, 64));
        // The right arm's front: source (0+4, 100+4), target (44, 20), three wide.
        assert_eq!(out.image.get(44, 20), img.get(4, 104));
        assert_eq!(out.image.get(46, 31), img.get(6, 115));
        // Its back face starts after the two sides and the front: target x 51.
        assert_eq!(out.image.get(51, 20), img.get(11, 104));
    }

    #[test]
    fn larger_images_than_the_model_says_are_scaled() {
        let geometry = serde_json::json!({
            "format_version": "1.8.0",
            "geometry.big:geometry.humanoid": {
                "texturewidth": 64, "textureheight": 64,
                "bones": [{"name": "head", "cubes": [{"origin": [-4, 24, -4], "size": [8, 8, 8], "uv": [0, 0]}]}]
            }
        });
        let geometry = serde_json::to_vec(&geometry).unwrap();
        let img = pattern(128, 128, 6);
        let out = to_java(&src(&img, br#"{"geometry":{"default":"geometry.big"}}"#, &geometry)).unwrap();
        // Front of the head: target (8, 8) is source texel (8, 8), image pixel (17, 17).
        assert_eq!(out.image.get(8, 8), img.get(17, 17));
    }

    #[test]
    fn mirrored_cubes_and_per_face_uvs() {
        let geometry = serde_json::json!({
            "format_version": "1.12.0",
            "minecraft:geometry": [{
                "description": {"identifier": "geometry.m", "texture_width": 64, "texture_height": 64},
                "bones": [
                    {"name": "leftLeg", "mirror": true, "cubes": [{"origin": [0, 0, -2], "size": [4, 12, 4], "uv": [0, 16]}]},
                    {"name": "body", "cubes": [{"origin": [-4, 12, -2], "size": [8, 12, 4], "uv": {
                        "north": {"uv": [40, 40], "uv_size": [8, 12]},
                        "south": {"uv": [56, 40], "uv_size": [-8, 12]}
                    }}]}
                ]
            }]
        });
        let geometry = serde_json::to_vec(&geometry).unwrap();
        let img = pattern(64, 64, 7);
        let out = to_java(&src(&img, br#"{"geometry":{"default":"geometry.m"}}"#, &geometry)).unwrap();
        // The left leg reads the right leg's texture mirrored, as Java's old-skin fix does.
        let legacy = java_skin(&Image::from_rgba(64, 32, &img.rgba[..64 * 32 * 4]).unwrap()).unwrap();
        for y in 52..64 {
            for x in 16..32 {
                assert_eq!(out.image.get(x, y), legacy.get(x, y), "left leg at {x},{y}");
            }
        }
        // The body's front comes from (40, 40); its back from 48..56, mirrored.
        assert_eq!(out.image.get(20, 20), img.get(40, 40));
        assert_eq!(out.image.get(32, 20), img.get(55, 40));
    }

    #[test]
    fn the_animated_face_is_drawn_over_the_head() {
        let geometry = serde_json::json!({
            "format_version": "1.14.0",
            "minecraft:geometry": [
                {"description": {"identifier": "geometry.p", "texture_width": 64, "texture_height": 64},
                 "bones": [{"name": "head", "cubes": [{"origin": [-4, 24, -4], "size": [8, 8, 8], "uv": [0, 0]}]}]},
                {"description": {"identifier": "geometry.face", "texture_width": 32, "texture_height": 32},
                 "bones": [{"name": "head", "cubes": [{"origin": [-4, 24, -4], "size": [8, 8, 8], "uv": [0, 0]}]}]}
            ]
        });
        let geometry = serde_json::to_vec(&geometry).unwrap();
        let img = pattern(64, 64, 8);
        let mut face = Image::new(32, 32);
        face.set(10, 12, [200, 100, 50, 0xff]); // one eye pixel on the front of the head
        let patch = br#"{"geometry":{"default":"geometry.p","animated_face":"geometry.face"}}"#;
        let out = to_java(&Source { face: Some(&face), ..src(&img, patch, &geometry) }).unwrap();
        assert_eq!(out.image.get(10, 12), [200, 100, 50, 0xff]);
        assert_eq!(out.image.get(11, 12), img.get(11, 12), "transparent face pixels leave the head alone");
    }
}
