//! Mannequins (vanilla `Mannequin`, an `Avatar`): a living entity shaped and drawn like a
//! player, with a player profile for its skin, hidden skin layers, a main hand, one of five
//! poses, a line of description under its name, and a switch that holds it still. It has
//! no AI, drops nothing and can be hurt and killed like any living entity.
//!
//! The people plugins put into the world (`server.spawn-npc`) are mannequins too. Those walk
//! where they are sent (`mob::errand`) and look at who is near; one that no plugin asked
//! anything of does nothing here that vanilla's does not.
//!
//! Java clients resolve the profile themselves, so it is kept and sent as it was given.
//! Bedrock players see a player figure with the profile's skin (`bedrock/mannequin.rs`).

use super::super::data::{Value, pose};
use super::super::kinds::{Behavior, Kind};
use super::super::nav::{self, Op};
use super::super::scene::Ent;
use super::super::types_gen::meta;
use super::super::{Cx, Mob};
use crate::nbt::{Compound, Tag};
use std::sync::Arc;

/// `PlayerModelPart` save names, bit `i` for entry `i`.
pub const PARTS: [&str; 7] = ["cape", "jacket", "left_sleeve", "right_sleeve", "left_pants_leg", "right_pants_leg", "hat"];
/// `ALL_LAYERS`: every skin layer shown.
pub const ALL_LAYERS: u8 = 0x7f;
/// `HumanoidArm`: left 0, right 1.
pub const RIGHT_HAND: i32 = 1;
/// The poses a mannequin may be saved with (`VALID_POSES`), with their save names.
const POSES: [(i32, &str); 5] = [
    (pose::STANDING, "standing"),
    (pose::CROUCHING, "crouching"),
    (pose::SWIMMING, "swimming"),
    (pose::FALL_FLYING, "fall_flying"),
    (pose::SLEEPING, "sleeping"),
];

/// `Avatar.POSES`: (width, height, eye height) in a pose. Standing 0.6 x 1.8, crouching 1.5
/// tall, swimming and gliding 0.6, sleeping and dying 0.2 across.
pub fn size(pose: i32) -> (f32, f32, f32) {
    match pose {
        pose::CROUCHING => (0.6, 1.5, 1.27),
        pose::FALL_FLYING | pose::SWIMMING | pose::SPIN_ATTACK => (0.6, 0.6, 0.4),
        pose::SLEEPING => (0.2, 0.2, 0.2),
        pose::DYING => (0.2, 0.2, 1.62),
        _ => (0.6, 1.8, 1.62),
    }
}

/// What a mannequin keeps beyond its synced data.
#[derive(Clone, Debug)]
pub struct Mannequin {
    /// The description line (shown unless hidden): `DEFAULT_DESCRIPTION` unless set.
    pub description: Arc<Tag>,
    /// `hideDescription`.
    pub hide_description: bool,
    /// How far off a player may be for them to look at (`npc.watches`); 0: at nobody.
    pub watches: f32,
    /// The way they faced before somebody came to look at.
    rest: Option<f32>,
}

/// What `watches` is saved as.
const WATCHES: &str = "flint:watches";

impl Default for Mannequin {
    fn default() -> Self {
        Mannequin { description: default_description(), hide_description: false, watches: 0.0, rest: None }
    }
}

/// `DEFAULT_DESCRIPTION`: the translated "NPC" label.
pub fn default_description() -> Arc<Tag> {
    let mut c = Compound::new();
    c.insert("translate", Tag::String("entity.minecraft.mannequin.label".into()));
    Arc::new(Tag::Compound(c))
}

/// `DEFAULT_PROFILE` (`ResolvableProfile.Static.EMPTY`) in its saved form.
pub fn empty_profile() -> Arc<Tag> {
    Arc::new(Tag::Compound(Compound::new()))
}

fn state(m: &Mob) -> Option<&Mannequin> {
    match &m.kind {
        Kind::Mannequin(s) => Some(s),
        _ => None,
    }
}

pub fn is_immovable(m: &Mob) -> bool {
    m.data.bool(meta::MANNEQUIN_IMMOVABLE)
}

/// The profile as it would be saved (`ResolvableProfile.CODEC`).
pub fn profile(m: &Mob) -> Arc<Tag> {
    match m.data.get(meta::MANNEQUIN_PROFILE) {
        Value::Profile(p) => p.clone(),
        _ => empty_profile(),
    }
}

/// `updateDescription`: the synced description is the line, or nothing when hidden.
fn update_description(m: &mut Mob) {
    let Some(s) = state(m) else { return };
    let v = if s.hide_description { None } else { Some(s.description.clone()) };
    m.data.set(meta::MANNEQUIN_DESCRIPTION, Value::Text(v));
}

/// `ExtraCodecs.PLAYER_NAME`: at most 16 characters, none of them blank or control.
fn valid_name(s: &str) -> bool {
    s.chars().count() <= 16 && s.chars().all(|c| c as u32 > 32 && (c as u32) < 127)
}

/// A UUID as the codecs read it: four ints, or the dashed string.
fn read_uuid(t: &Tag) -> Option<[i32; 4]> {
    match t {
        Tag::IntArray(a) if a.len() == 4 => Some([a[0], a[1], a[2], a[3]]),
        Tag::String(s) => {
            let u = uuid::Uuid::parse_str(s).ok()?.as_u128();
            Some([(u >> 96) as i32, (u >> 64) as i32, (u >> 32) as i32, u as i32])
        }
        _ => None,
    }
}

/// `ExtraCodecs.PROPERTY_MAP` in its list form: up to 16 `{name, value, signature?}`.
fn read_properties(t: &Tag) -> Option<Vec<Tag>> {
    let Tag::List(_, l) = t else { return None };
    if l.len() > 16 {
        return None;
    }
    l.iter()
        .map(|p| {
            let p = p.as_compound()?;
            let name = p.str("name").filter(|n| n.len() <= 64)?;
            let value = p.str("value").filter(|v| v.len() <= 32767)?;
            let mut out = Compound::new();
            out.insert("name", Tag::String(name.into()));
            out.insert("value", Tag::String(value.into()));
            if let Some(sig) = p.str("signature").filter(|s| s.len() <= 1024) {
                out.insert("signature", Tag::String(sig.into()));
            }
            Some(Tag::Compound(out))
        })
        .collect()
}

/// `ResolvableProfile.CODEC` read and written back: a bare player name, or a compound with
/// an optional name, id and properties plus the skin patch (texture, cape, elytra, model).
/// None when vanilla would refuse it (the mannequin keeps its profile then).
pub fn read_profile(t: &Tag) -> Option<Arc<Tag>> {
    let mut out = Compound::new();
    match t {
        Tag::String(s) if valid_name(s) => {
            out.insert("name", Tag::String(s.clone()));
        }
        Tag::Compound(c) => {
            if let Some(n) = c.get("name") {
                let n = n.as_str().filter(|n| valid_name(n))?;
                out.insert("name", Tag::String(n.into()));
            }
            if let Some(id) = c.get("id") {
                out.insert("id", Tag::IntArray(read_uuid(id)?.to_vec()));
            }
            if let Some(p) = c.get("properties") {
                let props = read_properties(p)?;
                if !props.is_empty() {
                    out.insert("properties", Tag::List(10, props));
                }
            }
            for key in ["texture", "cape", "elytra"] {
                if let Some(v) = c.get(key) {
                    let v = v.as_str()?;
                    let id = if v.contains(':') { v.to_string() } else { format!("minecraft:{v}") };
                    out.insert(key, Tag::String(id.into()));
                }
            }
            if let Some(v) = c.get("model") {
                let v = v.as_str().filter(|v| *v == "wide" || *v == "slim")?;
                out.insert("model", Tag::String(v.into()));
            }
        }
        _ => return None,
    }
    Some(Arc::new(Tag::Compound(out)))
}

/// `LAYERS_CODEC`: the list of hidden parts as a mask of the shown ones.
fn read_layers(t: &Tag) -> Option<u8> {
    let Tag::List(_, l) = t else { return None };
    let mut mask = ALL_LAYERS;
    for p in l {
        let i = PARTS.iter().position(|n| Some(*n) == p.as_str())?;
        mask &= !(1 << i);
    }
    Some(mask)
}

/// What a person of a plugin's does by themself: they go where they were sent and look at who
/// is near, and back to where they faced when nobody is.
fn think(m: &mut Mob, cx: &mut Cx) {
    let watches = state(m).map_or(0.0, |s| s.watches);
    let walks = m.errand.is_some() || !m.ai.nav.done();
    // (One who has just arrived has to be stopped.)
    let idle = m.ai.mover.op == Op::Wait && m.zza == 0.0 && !m.jumping && !m.ai.jump.jump;
    if idle && !walks && watches == 0.0 && m.ai.look.cooldown <= 0 {
        return;
    }
    if m.errand.is_some() {
        super::super::errand::tick(m, cx);
    }
    // They swim like anyone who is on their way (`FloatGoal`).
    if walks && m.floats() && m.rng.float() < 0.8 {
        m.ai.jump.jump();
    }
    let mut ways = std::mem::take(&mut m.ai.nav);
    ways.tick(m, cx);
    m.ai.nav = ways;
    if watches > 0.0 {
        let seen = if m.ai.nav.done() { who_is_near(m, cx, watches as f64) } else { None };
        watch(m, seen);
    }
    nav::move_tick(m, cx);
    if m.ai.look.cooldown > 0 {
        nav::look_tick(m, cx);
    }
    m.jumping = m.ai.jump.jump;
    m.ai.jump.jump = false;
}

/// The eyes of the nearest player to look at.
fn who_is_near(m: &Mob, cx: &Cx, within: f64) -> Option<[f64; 3]> {
    let players = cx.scene.players().filter(|p| p.alive() && !p.has(Ent::SPECTATOR));
    let (_, p) = players.map(|p| (p.dist_sqr(m.pos), p)).filter(|(d, _)| *d <= within * within).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)))?;
    Some(p.eye())
}

fn watch(m: &mut Mob, seen: Option<[f64; 3]>) {
    let (on_the_way, faces) = (!m.ai.nav.done(), m.body_yaw);
    let Kind::Mannequin(s) = &mut m.kind else { return };
    if on_the_way {
        s.rest = None;
        return;
    }
    if let Some(at) = seen {
        s.rest.get_or_insert(faces);
        return nav::look_at(m, at);
    }
    let Some(rest) = s.rest else { return };
    if super::super::wrap_degrees(faces - rest).abs() < 1.0 {
        s.rest = None;
        return;
    }
    let (eye, way) = (m.eye(), rest * super::super::DEG);
    nav::look_at(m, [eye[0] - super::super::sin(way) as f64 * 8.0, eye[1], eye[2] + super::super::cos(way) as f64 * 8.0]);
}

/// Change how far off they look at players.
pub fn set_watches(m: &mut Mob, within: f32) {
    if let Kind::Mannequin(s) = &mut m.kind {
        (s.watches, s.rest) = (within, None);
    }
}

pub fn watches(m: &Mob) -> f32 {
    state(m).map_or(0.0, |s| s.watches)
}

pub struct MannequinKind;
pub static MANNEQUIN: MannequinKind = MannequinKind;

impl Behavior for MannequinKind {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::Mannequin(Box::default());
        // A full air supply is the synced default (`getNonDefaultValues` leaves it out).
        m.data.define(meta::ENTITY_AIR_SUPPLY, Value::Int(300));
        m.data.define(meta::AVATAR_PLAYER_MAIN_HAND, Value::Int(RIGHT_HAND));
        m.data.define(meta::MANNEQUIN_DESCRIPTION, Value::Text(Some(default_description())));
        m.data.define(meta::MANNEQUIN_PROFILE, Value::Profile(empty_profile()));
        // The constructor sets every layer shown, which is not the synced default (none).
        m.data.set_byte(meta::AVATAR_PLAYER_MODE_CUSTOMISATION, ALL_LAYERS);
        m.ai.nav.can_float = true;
    }

    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if m.alive() && !m.no_ai {
            think(m, cx);
        }
    }

    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        size(m.pose())
    }

    /// `isImmobile`: an immovable mannequin, or a dying one.
    fn immobile(&self, m: &Mob) -> bool {
        is_immovable(m) || m.health <= 0.0
    }

    /// `isEffectiveAi` is false for an immovable one, so it never travels (not even down).
    fn travel(&self, m: &mut Mob, _cx: &mut Cx, _input: [f64; 3]) -> bool {
        is_immovable(m)
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        let Some(s) = state(m) else { return };
        c.insert("profile", (*profile(m)).clone());
        let shown = m.data.byte(meta::AVATAR_PLAYER_MODE_CUSTOMISATION);
        let hidden = PARTS.iter().enumerate().filter(|(i, _)| shown & (1 << i) == 0).map(|(_, n)| Tag::String((*n).into())).collect();
        c.insert("hidden_layers", Tag::List(8, hidden));
        let hand = if m.data.int(meta::AVATAR_PLAYER_MAIN_HAND) == 0 { "left" } else { "right" };
        c.insert("main_hand", Tag::String(hand.into()));
        // A pose outside the five (dying) fails to save the field.
        if let Some((_, name)) = POSES.iter().find(|(p, _)| *p == m.pose()) {
            c.insert("pose", Tag::String((*name).into()));
        }
        c.insert("immovable", Tag::Byte(is_immovable(m) as i8));
        if s.hide_description {
            c.insert("hide_description", Tag::Byte(1));
        } else if *s.description != *default_description() {
            c.insert("description", (*s.description).clone());
        }
        if s.watches > 0.0 {
            c.insert(WATCHES, Tag::Float(s.watches));
        }
    }

    fn load(&self, m: &mut Mob, c: &Compound) {
        if let Some(p) = c.get("profile").and_then(read_profile) {
            m.data.set(meta::MANNEQUIN_PROFILE, Value::Profile(p));
        }
        let layers = c.get("hidden_layers").and_then(read_layers).unwrap_or(ALL_LAYERS);
        m.data.set_byte(meta::AVATAR_PLAYER_MODE_CUSTOMISATION, layers);
        let hand = match c.str("main_hand") {
            Some("left") => 0,
            _ => RIGHT_HAND,
        };
        m.data.set_int(meta::AVATAR_PLAYER_MAIN_HAND, hand);
        let p = c.str("pose").and_then(|name| POSES.iter().find(|(_, n)| *n == name)).map_or(pose::STANDING, |(p, _)| *p);
        m.set_pose(p);
        m.data.set_bool(meta::MANNEQUIN_IMMOVABLE, c.get("immovable").and_then(Tag::as_i64).is_some_and(|v| v != 0));
        let hide = c.get("hide_description").and_then(Tag::as_i64).is_some_and(|v| v != 0);
        let description = c.get("description").map_or_else(default_description, |d| Arc::new(d.clone()));
        if let Kind::Mannequin(s) = &mut m.kind {
            s.hide_description = hide;
            s.description = description;
        }
        set_watches(m, c.get(WATCHES).and_then(Tag::as_f64).map_or(0.0, |v| v as f32));
        update_description(m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snbt(s: &str) -> Tag {
        crate::command::snbt::parse_str(s).ok().unwrap()
    }

    #[test]
    fn profiles_read_as_vanilla_saves_them() {
        let p = read_profile(&Tag::String("Notch".into())).unwrap();
        assert_eq!(p.as_compound().unwrap().str("name"), Some("Notch"));
        assert!(read_profile(&Tag::String("not a name".into())).is_none(), "spaces are not allowed");
        assert!(read_profile(&Tag::String("seventeen_letters".into())).is_none(), "16 at most");
        let p = read_profile(&snbt(r#"{id:"00000001-0000-0002-0000-000300000004",properties:[],model:"slim",texture:"a/b"}"#)).unwrap();
        let c = p.as_compound().unwrap();
        assert_eq!(c.get("id"), Some(&Tag::IntArray(vec![1, 2, 3, 4])), "a dashed id becomes four ints");
        assert!(c.get("properties").is_none(), "no properties are left out");
        assert_eq!((c.str("model"), c.str("texture")), (Some("slim"), Some("minecraft:a/b")));
        assert!(read_profile(&snbt(r#"{model:"tall"}"#)).is_none());
    }

    #[test]
    fn layers_are_saved_as_the_hidden_parts() {
        assert_eq!(read_layers(&snbt(r#"["hat","cape"]"#)), Some(ALL_LAYERS & !1 & !64));
        assert_eq!(read_layers(&snbt("[]")), Some(ALL_LAYERS));
        assert_eq!(read_layers(&snbt(r#"["tail"]"#)), None);
    }
}
