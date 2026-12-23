//! Skins of plugins for people who are no players (`content.skins`, `server.spawn-npc`). As
//! with mobs that look like people, a Java client has the picture from the pack, by the
//! texture the person's profile names, and a Bedrock client is sent it with the person
//! (`bedrock::mannequin`).

use super::CustomSkin;
use super::content::{JavaFiles, name_problem, split};
use super::mobs::{self, Skin};

const MAX_SKINS: usize = 1024;
/// Where the pack has them, next to the mobs' in `entity/`.
const FOLDER: &str = ":skin/";

/// One skin of a plugin's own.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnSkin {
    /// `market:keeper`.
    pub id: String,
    pub skin: Skin,
}

/// Those with nothing wrong, by id.
pub fn check(declared: Vec<(String, CustomSkin)>, left_out: &mut Vec<String>) -> Vec<OwnSkin> {
    let mut good: Vec<OwnSkin> = Vec::new();
    for (plugin, s) in declared {
        let id = format!("{plugin}:{}", s.name);
        let texture = format!("{plugin}{FOLDER}{}", s.name);
        match name_problem(&s.name).map_or_else(|| mobs::skin(&id, texture, &s.picture, s.slim), Err) {
            Err(why) => log::error!("plugin {plugin}: skin \"{}\" is left out: {why}", s.name),
            Ok(_) if good.iter().any(|g| g.id == id) => log::error!("plugin {plugin}: skin \"{}\" is declared twice; the first one counts", s.name),
            Ok(_) if good.len() >= MAX_SKINS => {
                let why = format!("plugin {plugin}: skin \"{}\" is left out: the server holds at most {MAX_SKINS} plugin skins", s.name);
                log::error!("{why}");
                left_out.push(why);
            }
            Ok(skin) => good.push(OwnSkin { id, skin }),
        }
    }
    good.sort_by(|a, b| a.id.cmp(&b.id));
    good
}

/// The skin's id by the texture a profile names (`market:skin/keeper`).
pub fn id_of(texture: &str) -> Option<String> {
    let (plugin, name) = texture.split_once(FOLDER)?;
    Some(format!("{plugin}:{name}"))
}

/// Their part of the Java pack.
pub fn java_files(skins: &[OwnSkin], out: &mut impl JavaFiles) {
    for s in skins {
        let (ns, path) = split(&s.skin.texture);
        out.file(&format!("assets/{ns}/textures/{path}.png"), &s.skin.png);
    }
}

#[cfg(test)]
mod tests {
    use super::super::content::tests::png;
    use super::*;

    /// A skin has the size of a player's and a name of its own; the others are left out.
    #[test]
    fn skins_are_checked_and_found_by_their_texture() {
        let declare =
            |name: &str, side: u32| ("market".to_string(), CustomSkin { name: name.into(), picture: png(side, [90, 60, 30, 255]), slim: name == "clerk" });
        let mut left_out = Vec::new();
        let good = check(vec![declare("keeper", 64), declare("clerk", 64), declare("tiny", 16), declare("Bad Name", 64), declare("clerk", 64)], &mut left_out);
        let told: Vec<(&str, &str, bool)> = good.iter().map(|s| (s.id.as_str(), s.skin.texture.as_str(), s.skin.slim)).collect();
        assert_eq!(told, [("market:clerk", "market:skin/clerk", true), ("market:keeper", "market:skin/keeper", false)]);
        assert_eq!(id_of(&good[1].skin.texture).as_deref(), Some("market:keeper"));
        assert_eq!(id_of("gems:entity/ruby_knight"), None);
        assert!(left_out.is_empty());

        struct Files(Vec<String>);
        impl JavaFiles for Files {
            fn file(&mut self, name: &str, _: &[u8]) {
                self.0.push(name.to_string());
            }
        }
        let mut files = Files(Vec::new());
        java_files(&good, &mut files);
        assert_eq!(files.0, ["assets/market/textures/skin/clerk.png", "assets/market/textures/skin/keeper.png"]);
    }
}
