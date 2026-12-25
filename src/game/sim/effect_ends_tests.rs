//! What Infested, Oozing, Weaving and Wind Charged leave behind (effect_ends.rs).

use super::environment_tests::join;
use super::interact_tests::{drain, level_events, sounds, survival};
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::effect::{self, Effect};
use crate::game::mob::types_gen::id as ty;

fn count(s: &Sim, kind: u16) -> usize {
    s.mobs.list.values().filter(|m| m.ty == kind && !m.removed && !m.dead).count()
}

fn webs(s: &Sim) -> usize {
    let web = registry().block("cobweb").unwrap().default;
    let near = -2..=2;
    near.clone().flat_map(|x| near.clone().flat_map(move |z| (-61..-57).map(move |y| [x, y, z]))).filter(|&p| s.bs(p) == web).count()
}

/// A pig with an effect, killed; the body is gone 20 ticks later.
fn kill_pig(s: &mut TestSim, e: u8) {
    s.rules.set("spawn_mobs", 0); // no wild slimes of the flat world
    let pig = s.summon("pig", [0.5, -60.0, 0.5]).unwrap();
    s.mobs.list.get_mut(&pig).unwrap().effects.push(Effect::new(e, 1000, 0));
    s.hurt_mob(pig, 100.0, DamageKind::Generic, None);
    let before = (count(s, ty::SLIME), webs(s));
    for _ in 0..19 {
        s.tick += 1;
        s.tick_mobs();
    }
    assert_eq!((count(s, ty::SLIME), webs(s)), before, "not while the body lies there");
    for _ in 0..3 {
        s.tick += 1;
        s.tick_mobs();
    }
}

/// `/effect give @a instant_health` does not bring anybody back.
#[test]
fn the_dead_are_not_healed() {
    let mut s = sim("the_dead_are_not_healed");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().health = 5.0;
    s.apply_now_or_add(id, Effect::new(effect::INSTANT_HEALTH, 1, 0));
    assert_eq!(s.players[&id].health, 9.0);
    s.hurt(id, 100.0, DamageKind::Generic, None, 0.0);
    s.apply_now_or_add(id, Effect::new(effect::INSTANT_HEALTH, 1, 2));
    let p = &s.players[&id];
    assert!(p.dead && p.health <= 0.0);
}

#[test]
fn killed_mobs_leave_slimes_and_cobwebs() {
    let mut s = sim("killed_mobs_leave_slimes_and_cobwebs");
    let (_, mut rx) = join(&mut s, [8.5, -60.0, 0.5]);
    kill_pig(&mut s, effect::OOZING);
    assert_eq!(count(&s, ty::SLIME), 2);
    assert!(s.mobs.list.values().filter(|m| m.ty == ty::SLIME).all(|m| crate::game::mob::kinds::cube::size(m) == 2));
    // An armour stand is gone at once, and leaves them too.
    let stand = s.summon("armor_stand", [0.5, -60.0, 0.5]).unwrap();
    s.console_command("effect give @e[type=armor_stand] oozing", false);
    s.console_command("kill @e[type=armor_stand]", false);
    assert!(s.mobs.list.get(&stand).is_none_or(|m| m.removed));
    s.tick += 1;
    s.tick_mobs();
    assert_eq!(count(&s, ty::SLIME), 4);
    s.mobs.list.values_mut().filter(|m| m.ty == ty::SLIME).take(2).for_each(|m| m.removed = true);
    // With as many slimes around as may cram together, none.
    s.mobs.list.values_mut().filter(|m| m.ty == ty::SLIME).for_each(|m| m.no_ai = true);
    s.rules.set("max_entity_cramming", 2);
    kill_pig(&mut s, effect::OOZING);
    assert_eq!(count(&s, ty::SLIME), 2);
    drain(&mut rx);
    // (Only every third try is at the floor's height: all 15 miss it once in 440 times.)
    for _ in 0..5 {
        kill_pig(&mut s, effect::WEAVING);
        if webs(&s) > 0 {
            break;
        }
    }
    let n = webs(&s);
    assert!((1..=3).contains(&n), "{n}");
    assert_eq!(level_events(&drain(&mut rx)).iter().filter(|e| e.0 == 3018).count(), n);
    s.rules.set("mob_griefing", 0);
    kill_pig(&mut s, effect::WEAVING);
    assert_eq!(webs(&s), n, "mob griefing is off");
}

#[test]
fn wind_charged_mobs_burst() {
    let mut s = sim("wind_charged_mobs_burst");
    let (id, mut rx) = join(&mut s, [2.5, -60.0, 0.5]);
    survival(&mut s, id);
    let health = s.players[&id].health;
    drain(&mut rx);
    kill_pig(&mut s, effect::WIND_CHARGED);
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(&**e, Event::Explosion { blast: Blast::WindCharged, .. })));
    assert_eq!(s.players[&id].health, health, "a push, no damage");
}

#[test]
fn hits_bring_silverfish_out_of_the_infested() {
    let mut s = sim("hits_bring_silverfish_out_of_the_infested");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.players.get_mut(&id).unwrap().effects.push(Effect::new(effect::INFESTED, 100000, 0));
    let mut hits = 0;
    for _ in 0..400 {
        let p = s.players.get_mut(&id).unwrap();
        (p.health, p.invulnerable) = (20.0, 0);
        hits += s.hurt(id, 1.0, DamageKind::Generic, None, 0.0) as i32;
    }
    assert_eq!(hits, 400);
    let n = count(&s, ty::SILVERFISH);
    // A tenth of the hits, one or two each: 60 on average.
    assert!((25..=110).contains(&n), "{n}");
    assert_eq!(sounds(&drain(&mut rx)).iter().filter(|n| **n == "entity.silverfish.hurt").count(), n);
}

#[test]
fn a_dead_players_effects_end_with_the_body_or_the_respawn() {
    let mut s = sim("a_dead_players_effects_end_with_the_body_or_the_respawn");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    for wait in [21, 5] {
        let before = count(&s, ty::SLIME);
        s.rules.set("max_entity_cramming", 0);
        s.players.get_mut(&id).unwrap().effects.push(Effect::new(effect::OOZING, 1000, 0));
        s.hurt(id, 1000.0, DamageKind::Kill, None, 0.0);
        for _ in 0..wait {
            s.tick += 1;
            s.tick_player(id);
        }
        assert_eq!(count(&s, ty::SLIME) - before, if wait == 21 { 2 } else { 0 });
        s.respawn(id);
        assert_eq!(count(&s, ty::SLIME) - before, 2);
    }
}

/// A Bedrock client keeps the effects it was told of when its player dies: it hears of their end.
#[test]
fn a_bedrock_client_hears_that_the_dead_have_no_effects() {
    let mut s = sim("a_bedrock_client_hears_that_the_dead_have_no_effects");
    for edition in [Edition::Java, Edition::Bedrock] {
        let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        survival(&mut s, id);
        let p = s.players.get_mut(&id).unwrap();
        p.snap.edition = edition;
        p.effects.push(Effect::new(effect::NIGHT_VISION, 1000, 0));
        s.hurt(id, 1000.0, DamageKind::Kill, None, 0.0);
        s.respawn(id);
        let ended = drain(&mut rx).iter().filter(|e| matches!(&***e, Event::EffectRemoved { effect: effect::NIGHT_VISION })).count();
        assert_eq!(ended, (edition == Edition::Bedrock) as usize, "{edition:?}");
    }
}

/// `/effect give` reaches a player whose body is gone, and its client is told.
#[test]
fn who_looks_at_the_death_screen_still_gets_effects() {
    let mut s = sim("who_looks_at_the_death_screen_still_gets_effects");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.hurt(id, 1000.0, DamageKind::Kill, None, 0.0);
    for _ in 0..25 {
        s.tick += 1;
        s.tick_player(id);
    }
    drain(&mut rx);
    s.add_effect(id, Effect::new(effect::INSTANT_HEALTH, 1, 0));
    s.tick_player(id);
    s.tick_player(id);
    let all = drain(&mut rx);
    assert!(all.iter().any(|e| matches!(&**e, Event::EffectSet { effect: effect::INSTANT_HEALTH, .. })));
    assert!(all.iter().any(|e| matches!(&**e, Event::EffectRemoved { effect: effect::INSTANT_HEALTH, .. })));
    assert!(s.players[&id].dead && s.players[&id].health <= 0.0, "it does not help");
}

/// Who dies while eating lets go of what they ate, for everybody to see.
#[test]
fn the_dead_stop_eating() {
    let mut s = sim("the_dead_stop_eating");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.players.get_mut(&id).unwrap().inv.set(0, ItemStack::new(crate::data::items::item_id("golden_apple").unwrap(), 1));
    s.use_item(id, 0);
    assert!(s.players[&id].using.is_some());
    while rx.try_recv().is_ok() {}
    s.hurt(id, 1000.0, DamageKind::Kill, None, 0.0);
    assert!(s.players[&id].using.is_none());
    assert!(drain(&mut rx).iter().any(|e| matches!(**e, Event::Using { hand: None, .. })));
}

/// Hunger goes on for a body that lies there, and its client hears of it; what runs out as the
/// body goes is not told.
#[test]
fn the_dead_still_get_hungry() {
    let mut s = sim("the_dead_still_get_hungry");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, id);
    s.s.difficulty = 2;
    s.hurt(id, 1000.0, DamageKind::Kill, None, 0.0);
    let p = s.players.get_mut(&id).unwrap();
    (p.food, p.saturation, p.exhaustion) = (10, 1.0, 0.0);
    p.effects.push(Effect::new(effect::HUNGER, 20, 255));
    while rx.try_recv().is_ok() {}
    for _ in 0..20 {
        s.tick += 1;
        s.tick_player(id);
    }
    // (19 ticks of 1.28: six times four points, the first of them out of what kept hunger away.)
    let p = &s.players[&id];
    assert_eq!((p.food, p.saturation), (5, 0.0));
    s.flush();
    let told: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(told.iter().any(|e| matches!(**e, Event::Health { food: 5, .. })));
    assert!(!told.iter().any(|e| matches!(**e, Event::EffectRemoved { .. })));
}

/// What Bedrock players are told of a mob's effects: the swirls, and no flames on one that
/// Fire Resistance protects. An omen is heard as it begins, once.
#[test]
fn a_mobs_effects_are_told_to_bedrock_players() {
    use crate::game::effect::{BAD_OMEN, Effect, FIRE_RESISTANCE, SPEED};
    let mut t = super::redstone_tests::sim("mob-swirls");
    let (_, mut rx) = super::environment_tests::join(&mut t, [0.5, -60.0, 0.5]);
    let cow = t.summon_nbt("cow", [3.5, -60.0, 0.5], &super::brain_tests::nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    super::brain_tests::run(&mut t, 3);
    while rx.try_recv().is_ok() {}
    assert!(t.mob_takes_effect(cow, Effect::new(SPEED, 600, 0), None));
    assert!(t.mob_takes_effect(cow, Effect::new(FIRE_RESISTANCE, 600, 0), None));
    assert!(t.mob_takes_effect(cow, Effect::new(BAD_OMEN, 600, 0), None));
    assert!(t.mob_takes_effect(cow, Effect::new(BAD_OMEN, 900, 1), None));
    super::brain_tests::run(&mut t, 2);
    let told = t.mobs.list[&cow].data.snapshot();
    assert_eq!((told.swirls, told.fireproof), (1 << 8 | 12 << 1, true));
    let heard = std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(&**e, Event::MobSound { bedrock: "apply_effect.bad_omen", entity: "minecraft:cow", .. })).count();
    assert_eq!(heard, 1);
}
