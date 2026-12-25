//! Firework rockets and elytra gliding on the flat test world (grass top at y = -61, so
//! players stand at y = -60).

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::*;
use crate::game::mob::projectile as pj;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::{id as ty, meta};
use crate::nbt::{Compound, Tag};

fn rockets(s: &Sim) -> Vec<i32> {
    let mut v: Vec<i32> = s.mobs.list.values().filter(|m| m.ty == ty::FIREWORK_ROCKET && !m.removed).map(|m| m.id).collect();
    v.sort_unstable();
    v
}

fn fly(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn burst(evs: &[Arc<Event>], id: i32) -> bool {
    evs.iter().any(|e| matches!(&**e, Event::MobUpdates(u) if u.iter().any(|u| matches!(u, MobUpdate::Event { id: i, event: 17 } if *i == id))))
}

/// A rocket item: a flight duration and that many small red stars.
fn rocket(flight: i8, stars: usize) -> ItemStack {
    let mut st = stack("firework_rocket", 16);
    let mut e = Compound::new();
    e.insert("shape", Tag::String("small_ball".into()));
    e.insert("colors", Tag::IntArray(vec![11743532]));
    e.insert("fade_colors", Tag::IntArray(Vec::new()));
    e.insert("has_trail", Tag::Byte(0));
    e.insert("has_twinkle", Tag::Byte(1));
    let mut fw = Compound::new();
    fw.insert("flight_duration", Tag::Byte(flight));
    fw.insert("explosions", Tag::List(10, (0..stars).map(|_| Tag::Compound(e.clone())).collect()));
    st.set_component("fireworks", Tag::Compound(fw));
    st
}

fn give(s: &mut Sim, id: i32, slot: usize, st: ItemStack) {
    s.players.get_mut(&id).unwrap().inv.set(slot, st);
}

#[test]
fn a_rocket_set_off_from_the_ground_rises_and_bursts() {
    let mut s = sim("fw_rise");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, rocket(1, 0));
    s.use_item_on(id, 0, 2, -61, 2, 1, [0.25, 1.0, 0.75], false);
    let r = rockets(&s);
    assert_eq!(r.len(), 1, "one rocket");
    assert_eq!(s.players[&id].inv.slots[0].count, 15, "used up");
    let m = &s.mobs.list[&r[0]];
    assert!((m.pos[0] - 2.25).abs() < 1e-9 && (m.pos[1] + 59.85).abs() < 1e-9 && (m.pos[2] - 2.75).abs() < 1e-9, "0.15 out of the face: {:?}", m.pos);
    let lifetime = pj::proj(m).unwrap().lifetime;
    assert!((20..=31).contains(&lifetime), "ten ticks a flight level, plus the rocket's own ten, plus 0..=11: {lifetime}");
    assert!(m.vel[1] == 0.05 && m.vel[0].abs() <= 0.002297, "{:?}", m.vel);
    drain(&mut rx);
    fly(&mut s, 1);
    assert!(drain(&mut rx).iter().any(|e| matches!(**e, Event::Sound { java: "entity.firework_rocket.launch", volume: 3.0, .. })), "launched");
    let y1 = s.mobs.list[&r[0]].pos[1];
    fly(&mut s, 5);
    let m = &s.mobs.list[&r[0]];
    assert!(m.pos[1] > y1 + 0.5, "speeding up as it rises: {y1} -> {}", m.pos[1]);
    assert!((m.vel[1] - (0.05 + 0.04 * 6.0)).abs() < 1e-9, "0.04 more a tick: {}", m.vel[1]);
    fly(&mut s, lifetime as u32 - 6);
    assert_eq!(rockets(&s).len(), 1, "still flying at its lifetime");
    fly(&mut s, 1);
    assert!(rockets(&s).is_empty(), "burst once past its lifetime");
    assert!(burst(&drain(&mut rx), r[0]), "entity event 17 draws the burst");
}

#[test]
fn stars_hurt_whoever_the_burst_can_see_within_five_blocks() {
    let mut s = sim("fw_damage");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let near = s.summon("cow", [3.5, -60.0, 0.5]).unwrap();
    let hidden = s.summon("cow", [-2.5, -60.0, 0.5]).unwrap();
    let far = s.summon("cow", [0.5, -60.0, 7.5]).unwrap();
    for y in -60..=-56 {
        for z in -2..=2 {
            s.command_setblock([-1, y, z], "stone");
        }
    }
    // Two stars: up to 5 + 2 x 2 = 9 damage.
    let mut m = pj::firework([0.5, -59.0, 0.5], rocket(0, 2));
    pj::proj_mut(&mut m).unwrap().lifetime = 0;
    m.vel = [0.0; 3];
    let r = s.add_mob(m);
    let (hp_near, hp_hidden, hp_far) = (s.mobs.list[&near].health, s.mobs.list[&hidden].health, s.mobs.list[&far].health);
    let hp = s.players[&id].health;
    fly(&mut s, 1);
    assert!(!s.mobs.list.contains_key(&r), "burst");
    // The cow's feet are 3.2 away after the rocket's first rise of 0.09.
    let lost = hp_near - s.mobs.list[&near].health;
    assert!(lost > 3.0 && lost < 9.0, "scaled by sqrt((5 - d) / 5): {lost}");
    assert_eq!(s.mobs.list[&hidden].health, hp_hidden, "behind stone");
    assert_eq!(s.mobs.list[&far].health, hp_far, "out of reach");
    assert!(s.players[&id].health < hp, "the player beside it too");

    // No stars, no damage.
    let mut m = pj::firework([3.5, -59.0, 0.5], rocket(0, 0));
    pj::proj_mut(&mut m).unwrap().lifetime = 0;
    s.add_mob(m);
    let before = s.mobs.list[&near].health;
    s.tick += 40;
    fly(&mut s, 1);
    assert_eq!(s.mobs.list[&near].health, before);
}

#[test]
fn crossbows_load_rockets_from_the_hand_and_shoot_them_straight() {
    let mut s = sim("fw_crossbow");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, 0, stack("crossbow", 1));
    give(&mut s, id, inventory::OFFHAND, rocket(1, 1));
    give(&mut s, id, 1, stack("arrow", 4));
    s.use_item(id, 0);
    for held in 0..26 {
        s.crossbow_tick(id, held);
        s.tick += 1;
    }
    s.stop_using(id);
    let loaded = super::projectile::charged(&s.players[&id].inv.slots[0]);
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].info().name, "firework_rocket", "a rocket in the off hand comes before arrows in the inventory");
    assert_eq!(s.players[&id].inv.slots[inventory::OFFHAND].count, 15);
    let cow = s.summon("cow", [0.5, -60.0, 8.5]).unwrap();
    let hp = s.mobs.list[&cow].health;
    // Aim at the cow's middle.
    s.players.get_mut(&id).unwrap().snap.pos.pitch = 5.0;
    s.use_item(id, 0);
    let r = rockets(&s);
    assert_eq!(r.len(), 1, "fired");
    let m = &s.mobs.list[&r[0]];
    assert!(pj::shot_at_angle(m));
    assert!((m.pos[1] - (-60.0 + 1.62 - 0.15_f32 as f64)).abs() < 1e-6, "from below the eyes: {}", m.pos[1]);
    let speed = (m.vel[0].powi(2) + m.vel[1].powi(2) + m.vel[2].powi(2)).sqrt();
    assert!((speed - 1.6).abs() < 0.1, "1.6 blocks a tick: {speed}");
    assert_eq!(s.players[&id].inv.slots[0].damage(), 3, "a rocket costs three points");
    let v0 = m.vel;
    fly(&mut s, 1);
    assert_eq!(s.mobs.list[&r[0]].vel, v0, "shot at an angle: no speeding up");
    fly(&mut s, 6);
    assert!(rockets(&s).is_empty(), "burst on the cow");
    assert!(s.mobs.list[&cow].health < hp - 4.0, "point blank: {}", s.mobs.list[&cow].health);
}

#[test]
fn dispensers_shoot_rockets_out_of_their_face() {
    let mut s = sim("fw_dispenser");
    let (_id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let cfg: serde_json::Value = serde_json::json!({"type": "minecraft:shoot_projectile", "offset": [0.0, 0.0, 0.0], "power": 0.5,
        "scale": 0.5000099999997474, "sound": {"pitch": 1.2, "sound": "minecraft:entity.firework_rocket.shoot", "volume": 1.0}, "uncertainty": 1.0});
    // Facing east (5).
    assert!(s.dispense_projectile([2, -60, 4], 5, &rocket(1, 0), &cfg));
    let r = rockets(&s);
    assert_eq!(r.len(), 1);
    let m = &s.mobs.list[&r[0]];
    assert!((m.pos[0] - 3.00001).abs() < 1e-6 && (m.pos[1] + 59.5).abs() < 1e-9, "{:?}", m.pos);
    assert!(pj::shot_at_angle(m) && m.vel[0] > 0.4, "{:?}", m.vel);
    assert_eq!(pj::proj(m).unwrap().item.count, 1);
}

#[test]
fn rockets_save_their_flight() {
    let mut m = pj::firework_shot(rocket(2, 1), [1.0, 2.0, 3.0], None);
    pj::proj_mut(&mut m).unwrap().life = 7;
    let back = crate::game::mob::save::load(&crate::game::mob::save::save(&m), 9).unwrap();
    let (a, b) = (pj::proj(&m).unwrap(), pj::proj(&back).unwrap());
    assert_eq!((b.life, b.lifetime), (a.life, a.lifetime));
    assert_eq!(pj::flight_duration(&b.item), 2);
    assert_eq!(pj::explosions(&b.item).len(), 1);
    assert!(pj::shot_at_angle(&back));
    assert!(matches!(back.data.get(meta::FIREWORK_ROCKET_ENTITY_ID_FIREWORKS_ITEM), crate::game::mob::data::Value::Item(i) if pj::flight_duration(i) == 2));
}

fn airborne(s: &mut Sim, id: i32, y: f64) {
    let p = s.players.get_mut(&id).unwrap();
    p.snap.pos.y = y;
    p.snap.pos.on_ground = false;
    p.melee.grounded = false;
}

#[test]
fn elytra_glide_only_in_the_air_and_wear_down_each_second() {
    let mut s = sim("fw_glide");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    give(&mut s, id, inventory::CHEST, stack("elytra", 1));
    // On the ground: refused, and told so.
    drain(&mut rx);
    s.player_glide(id, true);
    assert!(!s.players[&id].fall_flying);
    s.tell_of_players();
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::LookAgain { id: i, look } if *i == id && !look.gliding)), "the client is told to stop");
    airborne(&mut s, id, -40.0);
    s.player_glide(id, true);
    assert!(s.players[&id].fall_flying, "gliding");
    s.tell_of_players();
    assert!(s.players[&id].snap.look.gliding, "others see it");
    s.players.get_mut(&id).unwrap().fall_distance = 15.0;
    for _ in 0..20 {
        s.player_fall_flying(id);
    }
    assert_eq!(s.players[&id].inv.slots[inventory::CHEST].damage(), 1, "a point a second");
    assert_eq!(s.players[&id].fall_distance, 1.0, "the drop while gliding counts as a block");
    // Landing ends it.
    s.players.get_mut(&id).unwrap().snap.pos.on_ground = true;
    s.players.get_mut(&id).unwrap().melee.grounded = true;
    s.player_fall_flying(id);
    assert!(!s.players[&id].fall_flying);
    // Without an elytra, or with one about to break, there is no gliding.
    airborne(&mut s, id, -40.0);
    let mut worn = stack("elytra", 1);
    worn.set_damage(worn.max_damage() - 1);
    give(&mut s, id, inventory::CHEST, worn);
    s.player_glide(id, true);
    assert!(!s.players[&id].fall_flying);
}

#[test]
fn a_rocket_used_while_gliding_rides_along_and_hurts_with_stars() {
    let mut s = sim("fw_boost");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().snap.edition = crate::game::Edition::Bedrock;
    give(&mut s, id, inventory::CHEST, stack("elytra", 1));
    give(&mut s, id, 0, rocket(1, 0));
    // Not gliding: nothing happens in the air.
    airborne(&mut s, id, -40.0);
    s.use_item(id, 0);
    assert!(rockets(&s).is_empty());
    s.player_glide(id, true);
    s.use_item(id, 0);
    let r = rockets(&s);
    assert_eq!(r.len(), 1, "a boost");
    // A Bedrock client is told how long it is pushed, and pushes itself.
    let lasts = pj::proj(&s.mobs.list[&r[0]]).unwrap().lifetime;
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(**e, Event::Fx(crate::game::blockfx::Fx::Driven { ticks, .. }) if ticks == lasts)));
    assert!(!evs.iter().any(|e| matches!(**e, Event::Velocity(_))));
    assert_eq!(s.players[&id].inv.slots[0].count, 15);
    let m = &s.mobs.list[&r[0]];
    assert!(
        matches!(m.data.get(meta::FIREWORK_ROCKET_ENTITY_ATTACHED_TO_TARGET), crate::game::mob::data::Value::OptUint(Some(i)) if *i == id as u32),
        "the client pushes its own player"
    );
    // It follows the glider, at their hand.
    {
        let p = s.players.get_mut(&id).unwrap();
        p.snap.pos.x = 10.5;
        p.snap.pos.z = 5.5;
    }
    fly(&mut s, 1);
    let m = &s.mobs.list[&r[0]];
    let d = ((m.pos[0] - 10.5).powi(2) + (m.pos[2] - 5.5).powi(2)).sqrt();
    assert!((d - 0.5).abs() < 1e-6 && (m.pos[1] + 40.0).abs() < 1e-9, "half a block out: {:?}", m.pos);

    // A rocket with stars hurts the glider when it bursts.
    give(&mut s, id, 0, rocket(0, 1));
    s.use_item(id, 0);
    let r2 = *rockets(&s).last().unwrap();
    pj::proj_mut(s.mobs.list.get_mut(&r2).unwrap()).unwrap().lifetime = 0;
    let hp = s.players[&id].health;
    fly(&mut s, 1);
    assert!(!s.mobs.list.contains_key(&r2));
    assert_eq!(s.players[&id].health, hp - 7.0, "5 + 2 for its star");
}
