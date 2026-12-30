//! People who are no players, for plugins (plugin API 0.67): mannequins
//! (`mob::decor::mannequin`) with a skin of the plugin's choice, who walk, look and wave.

use super::arm::Motion;
use super::*;
use crate::game::component_format::component;
use crate::game::mob::decor::mannequin::{self, PARTS};
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::{attr, base, id as ty, meta};
use crate::game::mob::view::Region;
use crate::nbt::{Compound, Tag};
use crate::plugin as pl;

/// How fast they are: at 1.0 of `walk-to`'s speed they keep up with a player who walks.
const SPEED: f64 = 0.31;
/// The furthest they look at players.
const WATCHES_MAX: f32 = 64.0;
/// The name in the profile of one whose skin is not some player's.
const NOBODY: &str = "npc";
const POSES: [(pl::NpcPose, &str); 5] = [
    (pl::NpcPose::Standing, "standing"),
    (pl::NpcPose::Crouching, "crouching"),
    (pl::NpcPose::Swimming, "swimming"),
    (pl::NpcPose::Gliding, "fall_flying"),
    (pl::NpcPose::Sleeping, "sleeping"),
];
/// The flags in the order of the game's `PARTS`.
const HIDDEN: [pl::SkinParts; 7] = [
    pl::SkinParts::CAPE,
    pl::SkinParts::JACKET,
    pl::SkinParts::LEFT_SLEEVE,
    pl::SkinParts::RIGHT_SLEEVE,
    pl::SkinParts::LEFT_LEG,
    pl::SkinParts::RIGHT_LEG,
    pl::SkinParts::HAT,
];

fn text(s: &str) -> Tag {
    Tag::String(s.to_string())
}

/// A profile that games take as it is and look nobody up for: it has a name and an id, by
/// which one of the game's own skins stands in where it says nothing else.
fn whole(id: uuid::Uuid) -> Compound {
    let id = id.as_u128();
    let mut c = Compound::new();
    c.insert("name", text(NOBODY));
    c.insert("id", Tag::IntArray(vec![(id >> 96) as i32, (id >> 64) as i32, (id >> 32) as i32, id as i32]));
    c
}

/// The profile that gives a person this skin (`ResolvableProfile`).
pub(super) fn profile(plugin: &str, skin: &pl::NpcSkin, mut slim: Option<bool>, of: uuid::Uuid) -> Result<Compound, String> {
    let mut c = match skin {
        pl::NpcSkin::Default => whole(of),
        pl::NpcSkin::Player(name) => {
            let mut c = Compound::new();
            c.insert("name", text(name));
            if name.is_empty() || component("profile", &text(name)).err.is_some() {
                return Err(format!("\"{name}\" is no player's name"));
            }
            c
        }
        pl::NpcSkin::Custom(id) => {
            let id = if id.contains(':') { id.clone() } else { format!("{plugin}:{id}") };
            let own = pl::content::get().and_then(|c| c.skin(&id)).ok_or_else(|| format!("no plugin has a skin {id}"))?;
            slim = slim.or(Some(own.skin.slim));
            let mut c = whole(of);
            c.insert("texture", text(&own.skin.texture));
            c
        }
        pl::NpcSkin::Textures((value, signature)) => {
            let mut p = Compound::new();
            p.insert("name", text("textures"));
            p.insert("value", text(value));
            if let Some(s) = signature {
                p.insert("signature", text(s));
            }
            let mut c = whole(of);
            c.insert("properties", Tag::List(10, vec![Tag::Compound(p)]));
            if value.is_empty() || component("profile", &Tag::Compound(c.clone())).err.is_some() {
                return Err("those textures are none, or too long".into());
            }
            c
        }
    };
    if let Some(slim) = slim {
        c.insert("model", text(if slim { "slim" } else { "wide" }));
    }
    Ok(c)
}

/// Whose skin a profile gives, and whether it says what arms go with it.
fn skin_of(profile: &Compound) -> (pl::NpcSkin, Option<bool>) {
    let slim = profile.str("model").map(|m| m == "slim");
    if let Some(id) = profile.str("texture").and_then(pl::skins::id_of) {
        return (pl::NpcSkin::Custom(id), slim);
    }
    let textures = match profile.get("properties") {
        Some(Tag::List(_, l)) => l.iter().filter_map(Tag::as_compound).find(|p| p.str("name") == Some("textures")),
        _ => None,
    };
    if let Some(t) = textures {
        return (pl::NpcSkin::Textures((t.str("value").unwrap_or_default().to_string(), t.str("signature").map(str::to_string))), slim);
    }
    match profile.str("name") {
        Some(name) if profile.get("id").is_none() => (pl::NpcSkin::Player(name.to_string()), slim),
        _ => (pl::NpcSkin::Default, slim),
    }
}

/// What a mannequin is like, in a plugin's words.
fn read(m: &mob::Mob) -> pl::Npc {
    let mut c = Compound::new();
    m.b.save(m, &mut c);
    let told = |t: &Tag| crate::text::Text(t.clone()).to_legacy();
    let (skin, slim) = c.compound("profile").map_or((pl::NpcSkin::Default, None), skin_of);
    let shown = m.data.byte(meta::AVATAR_PLAYER_MODE_CUSTOMISATION);
    let hidden = HIDDEN.iter().enumerate().filter(|(i, _)| shown & (1 << i) == 0);
    pl::Npc {
        name: m.custom_name.as_deref().map(told),
        description: match m.data.get(meta::MANNEQUIN_DESCRIPTION) {
            mob::data::Value::Text(Some(t)) => Some(told(t)),
            _ => None,
        },
        skin,
        slim,
        hidden: hidden.fold(pl::SkinParts::empty(), |all, (_, p)| all | *p),
        pose: c.str("pose").and_then(|p| POSES.iter().find(|(_, n)| *n == p)).map_or(pl::NpcPose::Standing, |(p, _)| *p),
        left_handed: c.str("main_hand") == Some("left"),
        immovable: mannequin::is_immovable(m),
        invulnerable: m.invulnerable,
        watches: mannequin::watches(m),
    }
}

/// Whether they look as far as people do.
fn sees(npc: &pl::Npc) -> Result<(), String> {
    if (0.0..=WATCHES_MAX).contains(&npc.watches) {
        return Ok(());
    }
    Err(format!("they look 0 to {WATCHES_MAX} blocks far, not {}", npc.watches))
}

/// Make a mannequin what a plugin says.
fn write(m: &mut mob::Mob, plugin: &str, npc: &pl::Npc) -> Result<(), String> {
    sees(npc)?;
    let mut c = Compound::new();
    // One that keeps its skin keeps the profile, whoever wrote it.
    let was = read(m);
    let same = match (&was.skin, &npc.skin) {
        (pl::NpcSkin::Default, pl::NpcSkin::Default) => *mannequin::profile(m) != Tag::Compound(Compound::new()),
        (pl::NpcSkin::Player(a), pl::NpcSkin::Player(b)) => a == b,
        (pl::NpcSkin::Custom(a), pl::NpcSkin::Custom(b)) => a == b,
        (pl::NpcSkin::Textures(a), pl::NpcSkin::Textures(b)) => a == b,
        _ => false,
    };
    let profile = if same && was.slim == npc.slim {
        (*mannequin::profile(m)).clone()
    } else {
        Tag::Compound(profile(plugin, &npc.skin, npc.slim, uuid::Uuid::from_u128(m.uuid.as_u128()))?)
    };
    c.insert("profile", profile);
    let hidden = PARTS.iter().zip(HIDDEN).filter(|(_, p)| npc.hidden.contains(*p)).map(|(n, _)| text(n)).collect();
    c.insert("hidden_layers", Tag::List(8, hidden));
    c.insert("main_hand", text(if npc.left_handed { "left" } else { "right" }));
    c.insert("pose", text(POSES.iter().find(|(p, _)| *p == npc.pose).map_or("standing", |(_, n)| n)));
    c.insert("immovable", Tag::Byte(npc.immovable as i8));
    match &npc.description {
        Some(line) => c.insert("description", Text::plain(line.as_str()).0),
        None => c.insert("hide_description", Tag::Byte(1)),
    }
    let b = m.b;
    b.load(m, &c);
    mannequin::set_watches(m, npc.watches);
    m.set_custom_name(npc.name.as_ref().map(|n| Arc::new(Text::plain(n.as_str()).0)));
    m.data.set_bool(meta::ENTITY_CUSTOM_NAME_VISIBLE, npc.name.is_some());
    m.invulnerable = npc.invulnerable;
    if npc.immovable {
        mob::errand::call_off(m);
    }
    Ok(())
}

impl Sim {
    /// A mob, or a person of a plugin's: who can be told to walk and look.
    pub(super) fn plug_walker(&mut self, id: i32) -> Result<(), String> {
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        match self.mobs.list.get(&id) {
            Some(m) if m.t.is_a(base::MOB) || m.ty == ty::MANNEQUIN => Ok(()),
            _ => Err(format!("entity {id} is neither a mob nor a person")),
        }
    }

    pub(super) fn plug_spawn_npc(&mut self, plugin: &str, at: pl::Location, npc: &pl::Npc) -> Result<i32, String> {
        // Asked first, so that nobody is there for a moment who then goes again.
        sees(npc)?;
        profile(plugin, &npc.skin, npc.slim, uuid::Uuid::nil())?;
        let d = self.plug_enter(at.dimension)?;
        self.enter(d);
        let mut nbt = Compound::new();
        nbt.insert("Rotation", Tag::List(5, vec![Tag::Float(at.yaw), Tag::Float(at.pitch)]));
        let id = self.summon_nbt("mannequin", [at.x, at.y, at.z], &nbt).ok_or("nobody can stand there")?;
        let region = Region::new(&self.world);
        let m = self.mobs.list.get_mut(&id).ok_or("nobody can stand there")?;
        m.attrs.set_base(attr::MOVEMENT_SPEED, SPEED);
        write(m, plugin, npc)?;
        m.refit(&region);
        Ok(id)
    }

    fn mannequin(&mut self, id: i32) -> Option<&mut Box<mob::Mob>> {
        self.plug_find(id).then(|| self.mobs.list.get_mut(&id)).flatten().filter(|m| m.ty == ty::MANNEQUIN)
    }

    pub(super) fn plug_npc(&mut self, id: i32) -> Option<pl::Npc> {
        self.mannequin(id).map(|m| read(m))
    }

    pub(super) fn plug_set_npc(&mut self, plugin: &str, id: i32, npc: &pl::Npc) -> Result<(), String> {
        write(self.mannequin(id).ok_or("that is no person (minecraft:mannequin)")?, plugin, npc)?;
        let region = Region::new(&self.world);
        if let Some(m) = self.mobs.list.get_mut(&id) {
            m.refit(&region);
        }
        Ok(())
    }

    pub(super) fn plug_swing_arm(&mut self, id: i32, hand: pl::Hand) -> Result<(), String> {
        let offhand = hand == pl::Hand::OffHand;
        if let Some(p) = self.players.get(&id) {
            let slot = if offhand { inventory::OFFHAND } else { p.inv.selected };
            let motion = Motion::attack(&p.inv.slots[slot]);
            self.arm_swing(id, offhand, motion, true);
            return Ok(());
        }
        self.plug_walker(id)?;
        if let Some(m) = self.mobs.list.get_mut(&id) {
            let motion = Motion::attack(&m.equipment[if offhand { mob::slot::OFFHAND } else { mob::slot::MAINHAND }]);
            if m.swings(motion) {
                mob::body::swung(m);
                self.broadcast(Event::MobUpdates(vec![MobUpdate::Swing { id, offhand, motion }].into()));
            }
        }
        Ok(())
    }
}
