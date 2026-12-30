//! Banner patterns: the `banner_pattern` registry and its tags, layers as the
//! `banner_patterns` component stores them, dye colours, and Bedrock's names for them.

use crate::data::items;
use crate::nbt::{Compound, Tag};
use std::sync::OnceLock;

use super::item::ItemStack;

/// Vanilla `DyeColor`, in id order.
pub const DYES: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];

/// The most layers a banner takes in the loom.
pub const MAX_LAYERS: usize = 6;

pub fn dye_id(name: &str) -> Option<u8> {
    DYES.iter().position(|&d| d == name).map(|i| i as u8)
}

/// The colour a dye item gives (its `dye` component), if it is one.
pub fn dye_of(s: &ItemStack) -> Option<u8> {
    if s.is_empty() {
        return None;
    }
    dye_id(s.info().name.strip_suffix("_dye")?)
}

/// The base colour of a banner, from its item or block name (`red_banner`, `red_wall_banner`).
pub fn banner_color(name: &str) -> Option<u8> {
    let base = name.strip_suffix("_wall_banner").or_else(|| name.strip_suffix("_banner"))?;
    dye_id(base)
}

/// Pattern names (without `minecraft:`), indexed by network id.
pub fn patterns() -> &'static [&'static str] {
    static P: OnceLock<Vec<&'static str>> = OnceLock::new();
    P.get_or_init(|| crate::data::java_registry("banner_pattern").iter().map(|n| n.strip_prefix("minecraft:").unwrap_or(n)).collect())
}

pub fn pattern_id(name: &str) -> Option<u16> {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    patterns().iter().position(|&p| p == n).map(|i| i as u16)
}

/// A banner pattern tag's patterns, in the tag's order (the order the loom lists them in).
pub fn tag(name: &str) -> Vec<u16> {
    let mut out = Vec::new();
    tag_into(name.trim_start_matches('#').strip_prefix("minecraft:").unwrap_or(name.trim_start_matches('#')), &mut out, 0);
    out
}

fn tag_into(name: &str, out: &mut Vec<u16>, depth: u8) {
    if depth > 8 {
        return;
    }
    let Some(j) = items::datapack_json(&format!("tags/banner_pattern/{name}")) else { return };
    for v in j["values"].as_array().into_iter().flatten() {
        let s = match v {
            serde_json::Value::String(s) => s.as_str(),
            serde_json::Value::Object(o) => o.get("id").and_then(|x| x.as_str()).unwrap_or(""),
            _ => "",
        };
        if let Some(t) = s.strip_prefix('#') {
            tag_into(t.strip_prefix("minecraft:").unwrap_or(t), out, depth + 1);
        } else if let Some(i) = pattern_id(s) {
            if !out.contains(&i) {
                out.push(i);
            }
        }
    }
}

/// Bedrock's short name for a pattern (Geyser's `BannerPattern` table).
pub fn bedrock_code(name: &str) -> Option<&'static str> {
    Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
        "base" => "b",
        "square_bottom_left" => "bl",
        "square_bottom_right" => "br",
        "square_top_left" => "tl",
        "square_top_right" => "tr",
        "stripe_bottom" => "bs",
        "stripe_top" => "ts",
        "stripe_left" => "ls",
        "stripe_right" => "rs",
        "stripe_center" => "cs",
        "stripe_middle" => "ms",
        "stripe_downright" => "drs",
        "stripe_downleft" => "dls",
        "small_stripes" => "ss",
        "cross" => "cr",
        "straight_cross" => "sc",
        "triangle_bottom" => "bt",
        "triangle_top" => "tt",
        "triangles_bottom" => "bts",
        "triangles_top" => "tts",
        "diagonal_left" => "ld",
        "diagonal_up_right" => "rd",
        "diagonal_up_left" => "lud",
        "diagonal_right" => "rud",
        "circle" => "mc",
        "rhombus" => "mr",
        "half_vertical" => "vh",
        "half_horizontal" => "hh",
        "half_vertical_right" => "vhr",
        "half_horizontal_bottom" => "hhb",
        "border" => "bo",
        "curly_border" => "cbo",
        "gradient" => "gra",
        "gradient_up" => "gru",
        "bricks" => "bri",
        "globe" => "glb",
        "creeper" => "cre",
        "skull" => "sku",
        "flower" => "flo",
        "mojang" => "moj",
        "piglin" => "pig",
        "flow" => "flw",
        "guster" => "gus",
        _ => return None,
    })
}

pub fn by_bedrock_code(code: &str) -> Option<u16> {
    patterns().iter().position(|p| bedrock_code(p) == Some(code)).map(|i| i as u16)
}

/// The layers of a `banner_patterns` component (or a banner block entity's `patterns`):
/// (pattern id, dye id).
pub fn layers(t: Option<&Tag>) -> Vec<(u16, u8)> {
    let Some(Tag::List(_, l)) = t else { return Vec::new() };
    l.iter()
        .filter_map(|e| {
            let c = e.as_compound()?;
            let p = match c.get("pattern")? {
                Tag::String(s) => pattern_id(s)?,
                _ => return None, // an inline pattern definition: not one of vanilla's
            };
            Some((p, dye_id(c.str("color").unwrap_or("white"))?))
        })
        .collect()
}

pub fn layers_tag(layers: &[(u16, u8)]) -> Tag {
    Tag::List(
        10,
        layers
            .iter()
            .map(|&(p, d)| {
                let mut c = Compound::new();
                c.insert("pattern", Tag::String(crate::data::start_files::full(patterns()[p as usize])));
                c.insert("color", Tag::String(DYES[d as usize].into()));
                Tag::Compound(c)
            })
            .collect(),
    )
}

/// Whether these are the ominous banner's layers (Bedrock draws that one from its `Type`).
pub fn is_ominous(layers: &[(u16, u8)]) -> bool {
    layers.len() == OMINOUS.len() && layers.iter().zip(OMINOUS).all(|(&(p, d), (pn, dn))| patterns()[p as usize] == pn && DYES[d as usize] == dn)
}

const OMINOUS: [(&str, &str); 8] = [
    ("rhombus", "cyan"),
    ("stripe_bottom", "light_gray"),
    ("stripe_center", "gray"),
    ("border", "light_gray"),
    ("stripe_middle", "black"),
    ("half_horizontal", "light_gray"),
    ("circle", "light_gray"),
    ("border", "black"),
];

/// The other way of [`bedrock_patterns`]: the layers of a banner's data there, if it has any.
pub fn from_bedrock(c: &Compound) -> Option<Vec<(u16, u8)>> {
    if c.int("Type") == Some(1) {
        return OMINOUS.iter().map(|(p, d)| Some((pattern_id(p)?, dye_id(d)?))).collect();
    }
    let layer = |p: &Tag| {
        let p = p.as_compound()?;
        Some((by_bedrock_code(p.str("Pattern")?)?, (15 - p.int("Color")?).clamp(0, 15) as u8))
    };
    let layers: Vec<_> = c.list("Patterns")?.iter().filter_map(layer).collect();
    (!layers.is_empty()).then_some(layers)
}

/// Bedrock's `Patterns` list (colours count down from 15) and `Type` for these layers.
pub fn bedrock_patterns(layers: &[(u16, u8)], out: &mut Compound) {
    if is_ominous(layers) {
        out.insert("Type", Tag::Int(1));
        return;
    }
    if layers.is_empty() {
        return;
    }
    let list = layers
        .iter()
        .filter_map(|&(p, d)| {
            let mut c = Compound::new();
            c.insert("Pattern", Tag::String(bedrock_code(patterns()[p as usize])?.into()));
            c.insert("Color", Tag::Int(15 - d as i32));
            Some(Tag::Compound(c))
        })
        .collect();
    out.insert("Patterns", Tag::List(10, list));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_data() {
        assert!(patterns().len() >= 43, "{}", patterns().len());
        assert!(patterns().iter().all(|p| bedrock_code(p).is_some()), "every pattern has a Bedrock name");
        assert_eq!(tag("no_item_required").len(), 32);
        assert_eq!(tag("pattern_item/flower"), vec![pattern_id("flower").unwrap()]);
        assert_eq!(by_bedrock_code("rud"), pattern_id("diagonal_right"));
        assert_eq!(banner_color("red_wall_banner"), Some(14));
        let l = vec![(pattern_id("cross").unwrap(), 14)];
        assert_eq!(layers(Some(&layers_tag(&l))), l);
    }
}
