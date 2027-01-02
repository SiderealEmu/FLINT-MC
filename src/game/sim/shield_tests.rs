//! Shields (vanilla `BlocksAttacks`) on the flat test world (grass top at y = -61, so players
//! stand at y = -60).

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::*;
use crate::game::mob::projectile as pj;
use crate::game::mob::types_gen::id as ty;

/// Projectile ticks, clearing what was removed.
fn fly(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

/// An arrow flying straight at 1.5 a tick (3 damage), owned by no one.
fn arrow(s: &mut Sim, from: [f64; 3], dir: [f64; 3]) -> i32 {
    let mut a = pj::new(ty::ARROW, from);
    a.no_gravity = true;
    pj::shoot(&mut a, dir, 1.5, 0.0);
    s.add_mob(a)
}

fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn sounds(evs: &[Arc<Event>]) -> Vec<&'static str> {
    evs.iter().filter_map(|e| if let Event::Sound { java, .. } = **e { Some(java) } else { None }).collect()
}

/// A player facing south (yaw 0) with a shield in the off hand, raised and past its delay.
fn shield_up(s: &mut Sim, id: i32) {
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, stack("shield", 1));
    s.use_item(id, 1);
    assert!(s.players[&id].using.is_some(), "raised");
    assert!(!s.is_blocking(id), "not blocking for its first quarter second");
    s.tick += 5;
    assert!(s.is_blocking(id), "blocking after 5 ticks");
}

#[test]
fn a_raised_shield_stops_arrows_from_the_front_and_wears() {
    let mut s = sim("shield_arrow");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    shield_up(&mut s, id);
    drain(&mut rx);
    let front = arrow(&mut s, [0.5, -59.0, 6.5], [0.0, 0.0, -1.0]);
    fly(&mut s, 6);
    let evs = drain(&mut rx);
    assert_eq!(s.players[&id].health, 20.0, "no damage from the front");
    assert!(sounds(&evs).contains(&"item.shield.block"), "the block sound: {:?}", sounds(&evs));
    assert!(!evs.iter().any(|e| matches!(**e, Event::Hurt { .. })), "no hurt");
    assert!(s.mobs.list.get(&front).is_none_or(|a| a.vel[2] > 0.0), "the arrow bounced off");
    // 3 blocked: floor(1 + 3) of wear.
    assert_eq!(s.players[&id].inv.slots[inventory::OFFHAND].damage(), 4, "the shield wears");
    // From behind it hurts.
    s.tick += 20;
    s.players.get_mut(&id).unwrap().invulnerable = 0;
    arrow(&mut s, [0.5, -59.0, -5.5], [0.0, 0.0, 1.0]);
    fly(&mut s, 6);
    assert_eq!(s.players[&id].health, 17.0, "3 from behind");
}

/// What a data pack makes a shield of clangs as its data says, and as the player who holds it.
#[test]
fn a_shield_sounds_as_its_data_says() {
    let mut s = sim("shield_own_sound");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let own = crate::command::args::item_stack(r#"stick[blocks_attacks={block_sound:{sound_id:"test:clang",range:6}}]"#).ok().expect("an item");
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, own);
    s.use_item(id, 1);
    s.tick += 5;
    drain(&mut rx);
    arrow(&mut s, [0.5, -59.0, 6.5], [0.0, 0.0, -1.0]);
    fly(&mut s, 6);
    assert_eq!(s.players[&id].health, 20.0, "blocked");
    let heard = drain(&mut rx).iter().find_map(|e| if let Event::MobSound { java, source, .. } = **e { Some((java, source)) } else { None });
    assert_eq!(heard, Some(("test:clang", PLAYERS)));
    assert_eq!(crate::game::enchant_fx::sound_reach("test:clang", 1.0), 6.0);
}

/// A sound that a pack writes out says itself how far it carries, whoever makes it; and a horn
/// or a shield held up for as long as it goes is put down, which the client is told.
#[test]
fn own_sounds_carry_as_far_as_they_say_and_uses_end() {
    let mut s = sim("own_sounds_carry");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_, mut near) = join(&mut s, [1.5, -60.0, 0.5]);
    let (_, mut far) = join(&mut s, [6.5, -60.0, 0.5]);
    for (range, reaches) in [(3.0, false), (8.0, true)] {
        let own = crate::command::args::item_stack(&format!(r#"stick[equippable={{slot:head,equip_sound:{{sound_id:"test:put{range}",range:{range}}}}}]"#)).ok().expect("an item");
        s.players.get_mut(&id).unwrap().inv.set(inventory::HEAD, own);
        drain(&mut near);
        drain(&mut far);
        for i in 0..7 {
            let mut now = [0; 7];
            now[i] = 1;
            s.worn_changed(id, [0; 7], now);
        }
        let heard = |rx: &mut _| drain(rx).iter().any(|e| matches!(**e, Event::MobSound { java, .. } if java.starts_with("test:put")));
        assert!(heard(&mut near), "{range}");
        assert_eq!(heard(&mut far), reaches, "{range}");
    }
    let over = |rx: &mut _| drain(rx).iter().filter(|e| matches!(***e, Event::Fx(crate::game::blockfx::Fx::UseRanOut { .. }))).count();
    for (item, ticks) in [(r#"goat_horn[instrument={sound_event:"minecraft:block.bell.use",use_duration:1.0,range:16.0,description:"x"}]"#, 20), ("shield", 72_000)] {
        let item = crate::command::args::item_stack(item).ok().expect("an item");
        s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, item);
        s.use_item(id, 1);
        drain(&mut rx);
        s.tick += ticks - 2;
        s.run_tick();
        assert!(s.players[&id].using.is_some());
        assert_eq!(over(&mut rx), 0);
        s.run_tick();
        s.run_tick();
        assert!(s.players[&id].using.is_none());
        assert_eq!(over(&mut rx), 1);
    }
}

/// The blow that breaks a shield is stopped, but seen as a blow; each blow counts as a use.
#[test]
fn a_shield_that_breaks_is_no_longer_heard() {
    let mut s = sim("shield_breaks");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    shield_up(&mut s, id);
    s.players.get_mut(&id).unwrap().inv.slots[inventory::OFFHAND].set_damage(330);
    for (left, heard, hurt) in [(true, true, false), (false, false, true)] {
        drain(&mut rx);
        s.tick += 20;
        s.players.get_mut(&id).unwrap().invulnerable = 0;
        s.eng.damage_from = Some(super::shield::DamageFrom::at([0.5, -60.0, 4.5], None));
        assert!(!s.hurt(id, 3.0, DamageKind::MobAttack, None, 0.0));
        let evs = drain(&mut rx);
        assert_eq!(s.players[&id].inv.slots[inventory::OFFHAND].is_empty(), !left);
        assert_eq!(s.players[&id].health, 20.0);
        assert_eq!(sounds(&evs).contains(&"item.shield.block"), heard);
        assert_eq!(evs.iter().any(|e| matches!(**e, Event::Hurt { .. })), hurt);
    }
    assert_eq!(s.stat_value(id, crate::game::stats::Stat::item(crate::game::stats::USED, items::item_id("shield").unwrap())), 2);
}

#[test]
fn piercing_arrows_and_lava_get_past_a_shield() {
    let mut s = sim("shield_pierce");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    shield_up(&mut s, id);
    let a = arrow(&mut s, [0.5, -59.0, 6.5], [0.0, 0.0, -1.0]);
    pj::set_pierce_level(s.mobs.list.get_mut(&a).unwrap(), 1);
    fly(&mut s, 6);
    assert_eq!(s.players[&id].health, 17.0, "Piercing goes through");
    s.players.get_mut(&id).unwrap().invulnerable = 0;
    assert!(s.hurt(id, 4.0, DamageKind::Lava, None, 0.0), "lava bypasses shields");
}

#[test]
fn an_axe_knocks_a_shield_down_for_five_seconds() {
    let mut s = sim("shield_axe");
    let (a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, _rxb) = join(&mut s, [0.5, -60.0, 2.5]);
    shield_up(&mut s, a);
    // The attacker faces north, at the defender.
    s.players.get_mut(&b).unwrap().snap.pos.yaw = 180.0;
    s.players.get_mut(&b).unwrap().inv.set(0, stack("iron_axe", 1));
    s.players.get_mut(&b).unwrap().attack_ticker = 100;
    drain(&mut rx);
    s.attack(b, a);
    let evs = drain(&mut rx);
    assert_eq!(s.players[&a].health, 20.0, "the shield took the hit");
    assert!(s.players[&a].using.is_none(), "and went down");
    assert!(sounds(&evs).contains(&"item.shield.break"), "with the disable sound: {:?}", sounds(&evs));
    let shield = crate::data::items::item_id("shield").unwrap();
    assert!(s.on_cooldown(a, &ItemStack::new(shield, 1)), "on cooldown");
    assert!(evs.iter().any(|e| matches!(**e, Event::Cooldown { ticks: 100, .. })), "for 100 ticks");
    s.use_item(a, 1);
    assert!(s.players[&a].using.is_none(), "can't be raised while it cools down");
    // A sword hit is blocked but leaves the shield up.
    s.tick += 101;
    shield_up(&mut s, a);
    s.players.get_mut(&a).unwrap().invulnerable = 0;
    s.players.get_mut(&b).unwrap().inv.set(0, stack("iron_sword", 1));
    s.players.get_mut(&b).unwrap().attack_ticker = 100;
    s.attack(b, a);
    assert_eq!(s.players[&a].health, 20.0, "blocked");
    assert!(s.is_blocking(a), "still up");
}

#[test]
fn shields_block_blasts_and_snowballs_they_face() {
    let mut s = sim("shield_blast");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    shield_up(&mut s, id);
    s.explode([0.5, -60.0, 2.5], 2.0, false, super::explosion::Interaction::None, None, None);
    assert_eq!(s.players[&id].health, 20.0, "a blast in front is blocked");
    s.players.get_mut(&id).unwrap().invulnerable = 0;
    drain(&mut rx);
    let mut ball = pj::new(ty::SNOWBALL, [0.5, -59.0, 4.5]);
    ball.no_gravity = true;
    pj::shoot(&mut ball, [0.0, 0.0, -1.0], 1.0, 0.0);
    s.add_mob(ball);
    fly(&mut s, 6);
    let evs = drain(&mut rx);
    assert!(!evs.iter().any(|e| matches!(**e, Event::Hurt { .. } | Event::Velocity(_))), "no hurt, no push");
    assert!(sounds(&evs).contains(&"item.shield.block"), "{:?}", sounds(&evs));
    s.players.get_mut(&id).unwrap().invulnerable = 0;
    s.explode([0.5, -60.0, -1.5], 2.0, false, super::explosion::Interaction::None, None, None);
    assert!(s.players[&id].health < 20.0, "a blast behind is not");
}

#[test]
fn bedrock_players_raise_a_shield_by_sneaking() {
    let mut s = sim("shield_bedrock");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    s.bedrock_shield_sneak(id, true);
    assert!(s.players[&id].using.is_none(), "nothing to raise");
    s.bedrock_shield_sneak(id, false);
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, stack("shield", 1));
    s.bedrock_shield_sneak(id, true);
    assert_eq!(s.players[&id].using.as_ref().map(|u| u.hand), Some(1), "raised in the off hand");
    s.tick += 5;
    assert!(s.is_blocking(id));
    s.bedrock_shield_sneak(id, false);
    assert!(s.players[&id].using.is_none(), "lowered on standing up");
}

#[test]
fn a_bedrock_player_who_swings_is_open_to_blows() {
    let mut s = sim("shield_swing");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, stack("shield", 1));
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    let step = |s: &mut Sim, n: u64| {
        for _ in 0..n {
            s.tick += 1;
            s.tick_player(id);
        }
    };
    s.handle(ToGame::Sneak { id, sneaking: true });
    step(&mut s, 5);
    assert!(s.is_blocking(id));
    // A click or a release of the shield changes nothing.
    s.handle(ToGame::UseItem { id, hand: 1, seq: 0 });
    assert!(s.is_blocking(id), "still up after a click");
    s.handle(ToGame::ReleaseUse { id });
    assert!(s.is_blocking(id), "and after letting go");
    drain(&mut rx);
    s.handle(ToGame::SwingFor { id, source: "attack" });
    assert!(s.players[&id].using.is_none(), "down");
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::ShieldDown { ticks: 6, .. })));
    step(&mut s, 5);
    assert!(s.players[&id].using.is_none(), "until the arm is at rest");
    step(&mut s, 1);
    assert!(s.players[&id].using.is_some() && !s.is_blocking(id), "then it goes up");
    step(&mut s, 5);
    assert!(s.is_blocking(id));
    // A throw swings the arm, whether its game says so or not.
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, stack("snowball", 4));
    s.handle(ToGame::UseItem { id, hand: 0, seq: 0 });
    assert_eq!(s.players[&id].inv.held().count, 3);
    assert!(s.players[&id].using.is_none(), "down after a throw");
}

#[test]
fn seated_bedrock_players_hold_their_shield_up() {
    let mut s = sim("shield_seated");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let boat = s.summon("oak_boat", [0.5, -60.0, 0.5]).unwrap();
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, stack("shield", 1));
    assert!(s.start_riding(id, boat, true));
    s.tick_player(id);
    assert!(s.players[&id].using.is_none(), "a Java player uses it when it wants to");
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    s.tick_player(id);
    assert_eq!(s.players[&id].using.as_ref().map(|u| u.hand), Some(1));
    s.bedrock_shield_sneak(id, false);
    assert!(s.players[&id].using.is_some(), "still up: it sits");
    s.stop_riding(id);
    assert!(s.players[&id].using.is_none(), "lowered on getting off");
}

#[test]
fn any_item_with_blocks_attacks_blocks_as_its_component_says() {
    let mut s = sim("shield_component");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let mut sword = stack("iron_sword", 1);
    let mut r = crate::nbt::Compound::new();
    r.insert("base", crate::nbt::Tag::Float(0.0));
    r.insert("factor", crate::nbt::Tag::Float(0.5));
    let mut c = crate::nbt::Compound::new();
    c.insert("damage_reductions", crate::nbt::Tag::List(10, vec![crate::nbt::Tag::Compound(r)]));
    sword.set_component("blocks_attacks", crate::nbt::Tag::Compound(c));
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, sword);
    s.use_item(id, 0);
    assert!(s.is_blocking(id), "no delay by default");
    arrow(&mut s, [0.5, -59.0, 6.5], [0.0, 0.0, -1.0]);
    fly(&mut s, 6);
    assert_eq!(s.players[&id].health, 18.5, "half of 3 blocked");
}

/// A blow on a shield counts as one all the same: others hear the player get hurt, and its pets
/// know whom to go for.
#[test]
fn a_blocked_blow_is_heard_and_remembered() {
    let mut s = sim("shield_heard");
    let (id, mut own) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_, mut other) = join(&mut s, [4.5, -60.0, 0.5]);
    let zombie = s.summon("zombie", [0.5, -60.0, 2.5]).unwrap();
    shield_up(&mut s, id);
    drain(&mut own);
    drain(&mut other);
    assert!(!s.hurt(id, 3.0, DamageKind::MobAttack, Some(zombie), 0.0), "blocked");
    let hurt = |evs: Vec<Arc<Event>>| evs.iter().any(|e| matches!(&**e, Event::MobSound { java: "entity.player.hurt", .. }));
    assert_eq!((hurt(drain(&mut own)), hurt(drain(&mut other))), (false, true));
    let p = &s.players[&id];
    assert_eq!((p.health, p.hurt_by.map(|h| h.id)), (20.0, Some(zombie)));
}

/// Clients are told an arrow or a fireball that nobody shot as its own cause.
#[test]
fn an_arrow_nobody_shot_is_its_own_cause() {
    let mut s = sim("arrow_own_cause");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    for kind in [ty::ARROW, ty::SMALL_FIREBALL] {
        let mut m = pj::new(kind, [0.5, -59.0, 6.5]);
        m.no_gravity = true;
        pj::shoot(&mut m, [0.0, 0.0, -1.0], 1.5, 0.0);
        let shot = s.add_mob(m);
        fly(&mut s, 6);
        let hurt = drain(&mut rx).iter().find_map(|e| if let Event::Hurt { attacker, direct, .. } = &**e { Some((*attacker, *direct)) } else { None });
        assert_eq!(hurt, Some((Some(shot), Some(shot))));
        s.players.get_mut(&id).unwrap().invulnerable = 0;
    }
}

/// A blow that wears the shield out: nothing is left for an axe to knock aside, and the arm stays
/// up, with nothing in it, until the player lets go (a Bedrock player's goes down at once).
#[test]
fn a_shield_that_wears_out_is_not_knocked_aside() {
    let mut s = sim("shield_worn_out");
    let (a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, _rxb) = join(&mut s, [0.5, -60.0, 2.5]);
    shield_up(&mut s, a);
    let shield = s.players[&a].inv.slots[inventory::OFFHAND].clone();
    let slot = &mut s.players.get_mut(&a).unwrap().inv.slots[inventory::OFFHAND];
    slot.set_damage(slot.max_damage() - 1);
    let name = s.players[&b].snap.name.clone();
    s.console_command(&format!("attribute {name} attack_damage base set 9"), false); // (A blow of less than 3 wears nothing.)
    let by = s.players.get_mut(&b).unwrap();
    by.snap.pos.yaw = 180.0;
    by.inv.set(0, stack("iron_axe", 1));
    by.attack_ticker = 100;
    drain(&mut rx);
    s.attack(b, a);
    let evs = drain(&mut rx);
    assert_eq!(s.players[&a].health, 20.0, "the shield took the hit");
    assert!(s.players[&a].inv.slots[inventory::OFFHAND].is_empty(), "its last");
    assert!(!sounds(&evs).contains(&"item.shield.break"), "{:?}", sounds(&evs));
    assert!(!evs.iter().any(|e| matches!(**e, Event::Cooldown { .. } | Event::Using { .. })), "no cooldown, and not lowered");
    assert!(!s.on_cooldown(a, &shield));
    assert!(s.players[&a].using.is_some() && !s.is_blocking(a), "a raised arm blocks nothing");
    s.tick += 1;
    s.tick_player(a);
    assert!(s.players[&a].using.is_some(), "still up");
    s.stop_using(a);
    assert!(s.players[&a].using.is_none());
}
