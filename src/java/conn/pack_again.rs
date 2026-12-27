//! The pack built from what plugins add, for who is online while a live update brings other
//! plugins. A plugin's block is shown as a spare state of one of the game's own, its pictures in
//! texts are characters, and which ones those are is up to all the plugins together: with the pack
//! of before, a game would draw some of them as others, or as nothing. So the new pack is offered
//! where that is so (`JavaPack::means`). It costs the player the few seconds in which a game loads
//! a pack, so one that only looks a bit different waits until they join again.

use super::*;
use crate::plugin::content::JavaPack;

/// What a client knows of the pack, for the next process too (`Record`).
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub(super) struct PackTold {
    /// The one it was offered last: its id, and what it says.
    offered: Option<(String, u64)>,
    /// Where it reaches the server.
    at: Dialled,
}

/// What to do about a client that was offered `before` and has it or not.
#[derive(Debug, PartialEq)]
enum Offer {
    /// It has what it needs, or wants none.
    Keep,
    /// The new one, and the old one goes, if there was one.
    New(Option<Uuid>),
}

fn offer(before: &Option<(String, u64)>, has: bool, id: Uuid, means: u64) -> Offer {
    match before {
        None => Offer::New(None),
        Some((old, said)) if !has || *said == means || *old == id.to_string() => Offer::Keep,
        Some((old, _)) => Offer::New(Uuid::parse_str(old).ok()),
    }
}

fn now() -> Option<&'static JavaPack> {
    content::get().and_then(|c| c.java_pack())
}

impl PackTold {
    /// Of a client that joins now.
    pub(super) fn new(at: Dialled) -> PackTold {
        PackTold { offered: now().map(|p| (p.id.to_string(), p.means)), at }
    }
}

impl Play {
    /// A live update brought the client here: whether the pack it has will do.
    pub(super) fn offer_pack_again(&mut self, cfg: &Config) {
        let (Some(told), Some(p)) = (&mut self.pack_told, now()) else { return };
        let Offer::New(old) = offer(&told.offered, self.has_pack, p.id, p.means) else { return };
        told.offered = Some((p.id.to_string(), p.means));
        let url = plugin_pack_url(cfg, &told.at, &p.sha1);
        push_plugin_pack(&mut self.c, cb::PLAY_RESOURCE_PACK_PUSH, p, &url, cfg.plugins.require_pack);
        // (In this order: a game that waits for a download goes on with what it has until then.)
        if let Some(old) = old {
            self.c.send(cb::PLAY_RESOURCE_PACK_POP, |b| {
                b.bool(true); // this one, not all
                b.uuid(&old);
            });
        }
        self.pack_required = cfg.plugins.require_pack;
    }

    /// What the client says of a pack while it plays.
    pub(super) fn pack_answer(&mut self, r: &mut Reader) -> io::Result<()> {
        let pack = Uuid::from_u64_pair(r.i64_be()? as u64, r.i64_be()? as u64);
        let action = r.var()?;
        if self.pack_told.as_ref().and_then(|t| t.offered.as_ref()).is_none_or(|(id, _)| *id != pack.to_string()) {
            return Ok(());
        }
        match action {
            0 => self.set_has_pack(true),
            // On the way: accepted, downloaded.
            3 | 4 => {}
            1 if self.pack_required => {
                log::info!("Disconnecting {} due to resource pack {pack} rejection", self.name);
                self.kick_now(&crate::text::Text::key("multiplayer.requiredTexturePrompt.disconnect"));
            }
            _ => {
                log::debug!("{} plays without the plugin resource pack (answer {action})", self.name);
                self.has_pack = false;
            }
        }
        Ok(())
    }
}

/// Offer the pack, with a line for the question.
pub(super) fn push_plugin_pack(c: &mut Conn, packet: i32, p: &JavaPack, url: &str, required: bool) {
    c.send(packet, |b| {
        b.uuid(&p.id);
        b.str(url);
        b.str(&p.sha1);
        b.bool(required);
        b.bool(true);
        b.text_nbt("It holds the look of the items this server's plugins add.");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_is_offered_again_only_if_it_says_other_things() {
        let (old, new) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let had = Some((old.to_string(), 7));
        // One that only looks different, and the very same.
        assert_eq!(offer(&had, true, new, 7), Offer::Keep);
        assert_eq!(offer(&had, true, old, 8), Offer::Keep);
        assert_eq!(offer(&had, true, new, 8), Offer::New(Some(old)));
        // Whoever said no is not asked again, and who was never asked is.
        assert_eq!(offer(&had, false, new, 8), Offer::Keep);
        assert_eq!(offer(&None, false, new, 8), Offer::New(None));
    }

    /// Numbers stand for something else: blocks' states, characters, sounds, and which items there are.
    #[test]
    fn a_pack_says_what_its_numbers_stand_for() {
        let seal =
            |files: &[(&str, &str)]| JavaPack::seal("test", &files.iter().map(|(n, d)| (n.to_string(), d.as_bytes().to_vec())).collect::<Vec<_>>()).means;
        let (block, item) = ("assets/minecraft/blockstates/note_block.json", "assets/gems/items/ruby.json");
        let before = seal(&[(block, "a"), (item, "a"), ("assets/gems/textures/item/ruby.png", "a")]);
        assert_eq!(before, seal(&[(item, "b"), (block, "a"), ("assets/gems/textures/item/ruby.png", "b"), ("assets/gems/models/item/ruby.json", "b")]));
        assert_ne!(before, seal(&[(block, "b"), (item, "a")]));
        assert_ne!(before, seal(&[(block, "a")]));
        assert_ne!(before, seal(&[(block, "a"), (item, "a"), ("assets/gems/items/opal.json", "a")]));
        assert_ne!(before, seal(&[(block, "a"), (item, "a"), ("assets/minecraft/font/default.json", "a")]));
    }
}
