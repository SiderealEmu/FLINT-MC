//! Zombie villagers (vanilla `ZombieVillager` and `Zombie.convertVillagerToZombieVillager`):
//! zombies that keep a villager's looks, trades, gossip and experience. A golden apple fed to
//! one under Weakness starts a cure of 3 to 5 minutes (sped up by iron bars and beds nearby);
//! it ends with a villager that keeps everything and likes whoever cured it. Zombies of any
//! kind turn the villagers they kill into zombie villagers (half of them on normal, all on
//! hard).

use super::super::convert::{self, Params};
use super::super::scene::Ent;
use super::super::spawn::Group;
use super::super::types::get as type_of;
use super::super::types_gen::{base, id as ty, meta};
use super::super::{Action, Cx, Damage, Difficulty, Mob, combat, pickup, slot};
use super::villager::{self, Data};
use super::zombie::{Extra, extra};
use super::{Interact, Kind};
use crate::game::ItemStack;
use crate::game::effect::{self, Effect};
use crate::nbt::{Compound, Tag};
use uuid::Uuid;

/// What a zombie villager keeps besides the zombie state.
#[derive(Clone, Debug)]
pub struct State {
    /// `villagerConversionTime` (-1 when not converting).
    pub conversion: i32,
    /// `conversionStarter`: the player who fed the golden apple.
    pub starter: Option<Uuid>,
    /// The villager's trades and gossip, as saved ("Offers", "Gossips").
    pub offers: Option<Tag>,
    pub gossips: Option<Tag>,
    /// `villagerXp`.
    pub xp: i32,
}

impl Default for State {
    fn default() -> State {
        State { conversion: -1, starter: None, offers: None, gossips: None, xp: 0 }
    }
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(extra(m), Extra::Villager(_)) {
        *extra(m) = Extra::Villager(Box::default());
    }
    match extra(m) {
        Extra::Villager(s) => s,
        _ => unreachable!(),
    }
}

fn state_ref(m: &Mob) -> Option<&State> {
    match &m.kind {
        Kind::Zombie { x: Extra::Villager(s), .. } => Some(s),
        _ => None,
    }
}

/// The offers it keeps from when it was a villager.
pub fn set_offers(m: &mut Mob, offers: Option<Tag>) {
    st(m).offers = offers;
}

/// `initializeZombieVillagerData`: plains, a random profession (any of the fifteen), level 1.
pub fn create(m: &mut Mob) {
    let profession = m.rng.int(villager::PROFESSIONS.len() as i32);
    villager::set(m, Data { profession, ..Data::DEFAULT });
    st(m);
}

/// `finalizeSpawn` begins with `finalizeVillagerType`.
pub fn finalize_villager_type(m: &mut Mob, cx: &Cx) {
    villager::finalize_type(m, cx);
}

pub fn converting(m: &Mob) -> bool {
    m.data.bool(meta::ZOMBIE_VILLAGER_CONVERTING)
}

/// `removeWhenFarAway`: never while curing or once it has traded.
pub fn removable(m: &Mob) -> bool {
    !converting(m) && state_ref(m).is_none_or(|s| s.xp == 0)
}

/// Whether a golden apple would start the cure.
pub fn curable(m: &Mob, item: &ItemStack) -> bool {
    !item.is_empty() && item.info().name == "golden_apple" && m.has_effect(effect::WEAKNESS)
}

/// `mobInteract`: a golden apple starts the cure if the zombie villager has Weakness (and is
/// used up); without Weakness the click is taken but nothing happens.
pub fn interact(m: &mut Mob, cx: &mut Cx, player: &Ent, item: &ItemStack) -> Interact {
    if item.is_empty() || item.info().name != "golden_apple" {
        return Interact::Pass;
    }
    if !m.has_effect(effect::WEAKNESS) {
        return Interact::Silent;
    }
    let mut left = item.clone();
    left.shrink(1);
    let time = m.rng.int(2401) + 3600;
    start_converting(m, cx, Some(player.uuid), time);
    Interact::Consume(left)
}

/// The part of `startConverting` that data asks for too.
fn convert(m: &mut Mob, starter: Option<Uuid>, time: i32) {
    let s = st(m);
    s.starter = starter;
    s.conversion = time;
    m.data.set_bool(meta::ZOMBIE_VILLAGER_CONVERTING, true);
    combat::remove_effect(m, effect::WEAKNESS);
    // Strength min(difficulty - 1, 0): level I.
    combat::add_effect(m, Effect::new(effect::STRENGTH, time, 0));
}

/// `startConverting`: Weakness gives way to Strength for the whole cure, and the cure sound
/// plays (entity event 16 on Java, the remedy sound on Bedrock as Geyser does).
fn start_converting(m: &mut Mob, cx: &mut Cx, starter: Option<Uuid>, time: i32) {
    convert(m, starter, time);
    begin_heard(m, cx);
}

/// What tells of a cure that begins.
fn begin_heard(m: &mut Mob, cx: &mut Cx) {
    cx.push(Action::EntityEvent { id: m.id, event: 16 });
    if !m.silent {
        let pos = [m.pos[0], m.eye()[1], m.pos[2]];
        let volume = 1.0 + m.rng.float();
        let pitch = m.rng.float() * 0.7 + 0.3;
        cx.push(Action::Sound { java: "", bedrock: "remedy", pos, volume, pitch, source: m.b.sound_source(m), mob: None, block: 0 });
    }
}

/// Data was written into one that is in the world (`readAdditionalSaveData`): a cure that is under
/// way starts anew, and is heard to.
pub fn data_read(m: &mut Mob, cx: &mut Cx) {
    if converting(m) {
        begin_heard(m, cx);
    }
}

/// The cure ticking down (`tick`, before the zombie's own tick). True once it is a villager.
pub fn tick(m: &mut Mob, cx: &mut Cx) -> bool {
    if !m.alive() || !converting(m) {
        return false;
    }
    let amount = conversion_progress(m, cx);
    let s = st(m);
    s.conversion -= amount;
    if s.conversion <= 0 && convert::may(m, cx) {
        finish_conversion(m, cx);
        return true;
    }
    false
}

/// `getConversionProgress`: 1 a tick, and 1% of ticks up to 14 iron bars or beds within 4
/// blocks each add 1 more with a 30% chance.
fn conversion_progress(m: &mut Mob, cx: &Cx) -> i32 {
    let mut amount = 1;
    if m.rng.float() < 0.01 {
        let Some(tag) = crate::data::items::tags().block("speeds_up_zombie_villager_curing") else { return amount };
        let reg = crate::data::blocks::registry();
        let (x0, y0, z0) = (m.pos[0] as i32, m.pos[1] as i32, m.pos[2] as i32);
        let mut count = 0;
        'outer: for x in x0 - 4..x0 + 4 {
            for y in y0 - 4..y0 + 4 {
                for z in z0 - 4..z0 + 4 {
                    if count >= 14 {
                        break 'outer;
                    }
                    if tag.contains(reg.block_index(cx.view.block(x, y, z))) {
                        if m.rng.float() < 0.3 {
                            amount += 1;
                        }
                        count += 1;
                    }
                }
            }
        }
    }
    amount
}

/// `finishConversion`: the villager takes over, with the data, trades, gossip and experience;
/// guaranteed drops fall, and what is under Curse of Binding ends up in its inventory; it is
/// nauseous for 10 seconds and likes its curer.
fn finish_conversion(m: &mut Mob, cx: &mut Cx) {
    let mut v = convert::single(m, ty::VILLAGER, Params { keep_equipment: false, preserve_loot: false });
    // dropPreservedEquipment: what would always drop falls, binding-cursed items stay.
    for s in 0..slot::COUNT {
        if m.equipment[s].is_empty() {
            continue;
        }
        if pickup::prevents_armor_change(&m.equipment[s]) {
            // `EquipmentSlot.getIndex`: hands, armour from the feet up, body and saddle each
            // count from 0.
            let index = match s {
                slot::MAINHAND | slot::OFFHAND => s,
                slot::FEET..=slot::HEAD => s - slot::FEET,
                _ => 0,
            };
            villager::st(&mut v).inventory[index] = m.equipment[s].clone();
        } else if m.drop_chances[s] > 1.0 {
            let item = std::mem::take(&mut m.equipment[s]);
            m.equipment_dirty = true;
            combat::drop_item(m, cx, item);
        }
    }
    villager::set_finalized(&mut v, villager::finalized(m));
    villager::set(&mut v, villager::get(m));
    // `refreshBrain`: a brain for the profession it keeps.
    villager::refresh_brain_later(&mut v);
    let s = st(m).clone();
    let b = v.b;
    {
        let vs = villager::st(&mut v);
        if let Some(g) = &s.gossips {
            vs.kept.insert("Gossips", g.clone());
        }
        if let Some(o) = &s.offers {
            villager::set_offers_tag(vs, o);
        }
        vs.xp = s.xp;
    }
    b.finalize_spawn(&mut v, cx, &mut Group::default());
    if let Some(u) = s.starter.filter(|u| cx.scene.player_by_uuid(*u).is_some()) {
        // onReputationEvent(ZOMBIE_VILLAGER_CURED): +20 major and +25 minor positive gossip.
        let kept = villager::kept(&mut v);
        let mut gossips = kept.get("Gossips").cloned().unwrap_or(Tag::List(10, Vec::new()));
        add_gossip(&mut gossips, u, "major_positive", 20, 20);
        add_gossip(&mut gossips, u, "minor_positive", 25, 25);
        kept.insert("Gossips", gossips);
    }
    combat::add_effect(&mut v, Effect::new(effect::NAUSEA, 200, 0));
    if !m.silent {
        cx.push(Action::LevelEvent { pos: m.block_pos(), java: 1027, bedrock: 0, data: 0 });
        cx.push(Action::Sound { java: "", bedrock: "unfect", pos: m.pos, volume: 1.0, pitch: 1.0, source: 5, mob: Some((m.ty, m.is_baby())), block: 0 });
    }
    convert::finish(m, cx, v);
}

/// `GossipContainer.add`: a player's gossip of one type grows up to the type's maximum.
fn add_gossip(list: &mut Tag, target: Uuid, kind: &str, amount: i32, max: i32) {
    let Tag::List(_, items) = list else { return };
    let target_tag = super::super::save::uuid_tag(target);
    for e in items.iter_mut() {
        if let Tag::Compound(c) = e {
            if c.str("Type") == Some(kind) && c.get("Target") == Some(&target_tag) {
                let v = (c.int("Value").unwrap_or(0) as i32 + amount).min(max);
                c.insert("Value", Tag::Int(v));
                return;
            }
        }
    }
    let mut c = Compound::new();
    c.insert("Target", target_tag);
    c.insert("Type", Tag::String(kind.into()));
    c.insert("Value", Tag::Int(amount.min(max)));
    items.push(Tag::Compound(c));
    if let Tag::List(t, _) = list {
        *t = 10;
    }
}

/// `Zombie.killedEntity`: a villager killed by any zombie on normal (half the time) or hard
/// becomes a zombie villager instead of dying (`convertVillagerToZombieVillager`). True when it
/// did, so the villager drops nothing.
pub fn infect(victim: &mut Mob, cx: &mut Cx, d: &Damage) -> bool {
    if victim.ty != ty::VILLAGER {
        return false;
    }
    let Some(k) = d.attacker.and_then(|a| cx.scene.get(a)).cloned() else { return false };
    if !type_of(k.ty).is_a(base::ZOMBIE) {
        return false;
    }
    zombify(victim, cx, (!k.has(Ent::SILENT)).then(|| k.pos.map(|v| v.floor() as i32)))
}

/// A villager turns into a zombie villager: always on hard, half the time on normal. It is heard
/// where its killer stands.
pub fn zombify(victim: &mut Mob, cx: &mut Cx, heard: Option<[i32; 3]>) -> bool {
    match cx.difficulty {
        Difficulty::Hard => {}
        Difficulty::Normal => {
            if victim.rng.bool() {
                return false;
            }
        }
        _ => return false,
    }
    let mut z = convert::single(victim, ty::ZOMBIE_VILLAGER, Params { keep_equipment: true, preserve_loot: true });
    villager::set_finalized(&mut z, villager::finalized(victim));
    let b = z.b;
    b.finalize_spawn(&mut z, cx, &mut Group { started: true, baby: false, flag: true, ..Group::default() });
    villager::set(&mut z, villager::get(victim));
    let (gossips, offers, xp) = match &victim.kind {
        Kind::Villager(v) => (Some(v.kept.get("Gossips").cloned().unwrap_or(Tag::List(10, Vec::new()))), villager::offers_tag(victim), v.xp),
        _ => (None, None, 0),
    };
    let s = st(&mut z);
    s.gossips = gossips;
    s.offers = offers;
    s.xp = xp;
    if let Some(pos) = heard {
        cx.push(Action::LevelEvent { pos, java: 1026, bedrock: 0, data: 0 });
    }
    convert::finish(victim, cx, z);
    true
}

pub fn save(m: &Mob, c: &mut Compound) {
    c.insert("VillagerData", villager::to_nbt(villager::get(m)));
    c.insert("VillagerDataFinalized", Tag::Byte(villager::finalized(m) as i8));
    let Some(s) = state_ref(m) else { return };
    if let Some(o) = &s.offers {
        c.insert("Offers", o.clone());
    }
    if let Some(g) = &s.gossips {
        c.insert("Gossips", g.clone());
    }
    c.insert("ConversionTime", Tag::Int(if converting(m) { s.conversion } else { -1 }));
    if let Some(u) = s.starter {
        c.insert("ConversionPlayer", super::super::save::uuid_tag(u));
    }
    c.insert("Xp", Tag::Int(s.xp));
}

pub fn load(m: &mut Mob, c: &Compound) {
    let d = c.get("VillagerData").and_then(villager::from_nbt);
    if c.flag("VillagerDataFinalized") || d.is_some() {
        villager::set_finalized(m, true);
        let d = d.unwrap_or_else(|| villager::get(m));
        villager::set(m, d);
    }
    let offers = c.compound("Offers").filter(|o| o.get("Recipes").is_none_or(|r| r.as_list().is_some())).map(|o| Tag::Compound(crate::game::trade::offers_to_nbt(&crate::game::trade::offers_from_nbt(o))));
    let gossips = c.get("Gossips").and_then(villager::read_gossips).map(villager::gossips_tag);
    let time = c.int("ConversionTime").unwrap_or(-1) as i32;
    let starter = c.get("ConversionPlayer").and_then(super::super::save::uuid_of);
    let xp = c.int("Xp").unwrap_or(0) as i32;
    let s = st(m);
    s.offers = offers;
    s.gossips = gossips;
    s.xp = xp;
    if time != -1 {
        convert(m, starter, time); // (The sound: `data_read`, for one that somebody sees.)
    } else {
        s.conversion = -1;
        m.data.set_bool(meta::ZOMBIE_VILLAGER_CONVERTING, false);
    }
}
