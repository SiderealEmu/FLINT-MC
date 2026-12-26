//! The dragon fight (dragon_fight.rs) with the dragon and crystals it runs (mob/dragon.rs,
//! mob/crystal.rs).

use super::dragon_fight::{Fight, Stage};
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::game::command_out::{BossOp, CmdEvent};
use crate::game::mob::dragon::{self, FightEvent, Phase};
use crate::game::mob::types_gen::id as mob_id;
use crate::world::worldgen::feature::nether_end::spikes_for_seed;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

/// The vanilla order of the 20 gateways for three seeds (`Util.shuffle` with
/// `RandomSource.createThreadLocalInstance(seed)`, run on the 26.4.1 server jar).
#[test]
fn gateways_are_shuffled_by_the_seed_as_in_vanilla() {
    assert_eq!(Fight::new(12345).gateways, [12, 5, 19, 16, 14, 8, 2, 3, 6, 7, 10, 18, 17, 9, 4, 13, 0, 15, 1, 11]);
    assert_eq!(Fight::new(0).gateways, [6, 1, 15, 17, 4, 18, 12, 11, 14, 7, 19, 3, 16, 9, 8, 10, 2, 13, 5, 0]);
    assert_eq!(Fight::new(-7).gateways, [15, 1, 0, 18, 6, 13, 17, 11, 5, 7, 4, 12, 9, 3, 19, 8, 14, 16, 10, 2]);
}

#[test]
fn fight_saves_in_vanilla_format() {
    let mut f = Fight::new(1);
    f.needs_scan = false;
    f.killed = true;
    f.previously_killed = true;
    f.stage = Some(Stage::SummoningPillars);
    f.respawn_time = 37;
    f.dragon = Some(uuid::Uuid::from_u128(0x1234_5678_9abc_def0_1122_3344_5566_7788));
    f.exit = Some([0, 61, 0]);
    f.gateways = vec![3, 1, 4];
    f.respawn_crystals = vec![uuid::Uuid::from_u128(7), uuid::Uuid::from_u128(8)];
    let c = f.to_nbt();
    assert_eq!(c.str("respawn_stage"), Some("summoning_pillars"));
    assert!(matches!(c.get("dragon_uuid"), Some(crate::nbt::Tag::IntArray(v)) if v.len() == 4));
    assert!(matches!(c.get("exit_portal_location"), Some(crate::nbt::Tag::IntArray(v)) if v == &[0, 61, 0]));
    let g = Fight::from_nbt(&c, 1);
    assert_eq!((g.needs_scan, g.killed, g.previously_killed, g.stage, g.respawn_time), (false, true, true, Some(Stage::SummoningPillars), 37));
    assert_eq!((g.dragon, g.exit, g.gateways.clone(), g.respawn_crystals.clone()), (f.dragon, f.exit, vec![3, 1, 4], f.respawn_crystals.clone()));
    // A fresh save gets its gateways from the seed.
    let fresh = Fight::from_nbt(&crate::nbt::Compound::new(), 12345);
    assert!(fresh.needs_scan);
    assert_eq!(fresh.gateways, Fight::new(12345).gateways);
}

/// The same when a plugin wants it back.
#[test]
fn a_plugin_calls_the_dragon_back() {
    use crate::plugin::{Dimension, Host};
    let (mut t, a, _ra) = end_island("dragon-plugin");
    let end = Dimension::TheEnd;
    let d = until_dragon(&mut t);
    let seen = Host::dragon_fight(&mut *t, end).expect("a fight");
    assert_eq!((seen.dragon, seen.beaten, seen.returning, seen.players), (Some(d), false, false, vec![a]));
    assert_eq!(Host::respawn_dragon(&mut *t, end), Err("the dragon lives".into()));
    assert!(Host::dragon_fight(&mut *t, Dimension::Overworld).is_none());
    t.enter(Dim::End);
    let uuid = t.mobs.list[&d].uuid;
    t.fight_event(FightEvent::Killed { uuid });
    t.mobs.list.get_mut(&d).unwrap().removed = true;
    run(&mut t, 2);
    let seen = Host::dragon_fight(&mut *t, end).unwrap();
    assert_eq!((seen.dragon, seen.beaten, seen.beaten_before, seen.returning), (None, true, true, false));
    let exit = seen.exit.unwrap();
    Host::respawn_dragon(&mut *t, end).unwrap();
    assert_eq!(Host::respawn_dragon(&mut *t, end), Err("it is on its way".into()));
    t.enter(Dim::End);
    let crystals: Vec<[f64; 3]> = t.mobs.list.values().filter(|m| m.ty == mob_id::END_CRYSTAL && (m.pos[1] - exit.y as f64 - 1.0).abs() < 0.1).map(|m| m.pos).collect();
    assert_eq!(crystals.len(), 4, "{crystals:?}");
    assert!((0..700).any(|_| {
        run(&mut t, 1);
        !t.fight.as_ref().unwrap().killed
    }));
    let back = Host::dragon_fight(&mut *t, end).unwrap();
    assert!(back.dragon.is_some_and(|new| new != d) && !back.returning && back.beaten_before);
    // Nobody is there any more.
    t.enter(Dim::End);
    let uuid = t.fight.as_ref().unwrap().dragon.unwrap();
    t.fight_event(FightEvent::Killed { uuid });
    t.fight.as_mut().unwrap().bar_players.clear();
    assert_eq!(Host::respawn_dragon(&mut *t, end), Err("nobody is near the middle of the End".into()));
}

/// A test world with a player standing on an end stone island in the End (the active level).
fn end_island(name: &str) -> (TestSim, i32, Rx) {
    let mut t = sim(name);
    // No wild endermen: one wandering onto the portal is in the way of a crystal.
    t.rules.set("spawn_mobs", 0);
    let (a, ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.change_dimension(a, Dim::End, Pos { x: 0.5, y: 61.0, z: 20.5, yaw: 0.0, pitch: 0.0, on_ground: true }, false);
    t.enter(Dim::End);
    let stone = st("end_stone", &[]);
    // Four blocks thick: the dragon breaks blocks it flies through, and orbs must not fall
    // through a hole into the void.
    for x in -30..=30 {
        for z in -30..=30 {
            if x * x + z * z <= 30 * 30 {
                for y in 57..=60 {
                    t.set_block_flags([x, y, z], stone, fl::CLIENTS | fl::KNOWN_SHAPE);
                }
            }
        }
    }
    (t, a, ra)
}

/// End level ticks as the server runs them.
pub(super) fn run(t: &mut Sim, n: usize) {
    for _ in 0..n {
        t.tick += 1;
        t.tick_one_level(true);
    }
}

/// Tick until the arena has loaded and the fight has a dragon. The arena's chunks generate
/// on other threads, so this waits by the clock: a busy 2-core machine can take a while.
pub(super) fn until_dragon(t: &mut Sim) -> i32 {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
    while std::time::Instant::now() < deadline {
        run(t, 1);
        if let Some(u) = t.fight.as_ref().and_then(|f| f.dragon) {
            if let Some(m) = t.mobs.list.values().find(|m| m.uuid == u) {
                return m.id;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("no dragon; fight: {:?}", t.fight);
}

fn bar_ops(evs: &[Arc<Event>]) -> Vec<BossOp> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::Cmd(c) => match &**c {
                CmdEvent::BossBar { op, .. } => Some(op.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[test]
fn a_new_end_gets_a_podium_a_dragon_and_a_boss_bar() {
    let (mut t, a, mut ra) = end_island("dragon-new");
    let d = until_dragon(&mut t);
    let f = t.fight.as_ref().unwrap();
    assert!(!f.needs_scan && !f.killed && !f.previously_killed);
    assert_eq!(f.exit, Some([0, 60, 0]), "the exit portal sits on the island's top block");
    // The inactive podium: bedrock ring and column, no portal yet.
    assert_eq!(t.bs([0, 63, 0]), st("bedrock", &[]));
    assert_eq!(t.bs([3, 60, 0]), st("bedrock", &[]));
    assert_eq!(t.bs([1, 60, 0]), ids::AIR, "no portal before the dragon dies");
    let m = &t.mobs.list[&d];
    assert!(m.pos[0].abs() < 1.0 && m.pos[2].abs() < 1.0 && (m.pos[1] - 128.0).abs() < 1.0, "made at 0 128 0 (one tick ago): {:?}", m.pos);
    assert_eq!(dragon::dragon(m).unwrap().phase, Phase::HoldingPattern);
    // Java clients number the parts after the dragon: those ids stay free.
    assert!(t.next_id > d + 8, "part ids are reserved");
    assert_eq!(t.dragon_part(d + 1), Some((d, dragon::part::HEAD)));
    assert_eq!(t.dragon_part(d + 8), Some((d, dragon::part::WING2)));
    assert_eq!(t.dragon_part(d + 9), None);
    let ops = bar_ops(&drain(&mut ra));
    assert!(matches!(ops.first(), Some(BossOp::Add { color: 0, style: 0, flags: 6, .. })), "pink bar with music and fog: {ops:?}");
    assert_eq!(t.fight.as_ref().unwrap().bar_players, vec![a]);
    // The dragon flies its circuit and keeps the bar up to date.
    let start = t.mobs.list[&d].pos;
    run(&mut t, 100);
    let now = t.mobs.list[&d].pos;
    assert!((now[0] - start[0]).abs() + (now[2] - start[2]).abs() > 5.0, "the dragon flies: {start:?} -> {now:?}");
    // Leaving the arena takes the bar away.
    let p = t.players.get_mut(&a).unwrap();
    p.snap.pos.x = 400.0;
    run(&mut t, 21);
    assert!(matches!(bar_ops(&drain(&mut ra)).last(), Some(BossOp::Remove)));
    assert!(t.fight.as_ref().unwrap().bar_players.is_empty());
}

#[test]
fn dragon_parts_take_hits_as_in_vanilla() {
    let (mut t, a, _ra) = end_island("dragon-hits");
    let d = until_dragon(&mut t);
    t.players.get_mut(&a).unwrap().gamemode = 0;
    let hit = |t: &mut Sim, part: usize| -> f32 {
        let at = dragon::dragon(&t.mobs.list[&d]).unwrap().parts[part];
        let p = t.players.get_mut(&a).unwrap();
        (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z) = (at[0] + 0.5, at[1], at[2]);
        p.attack_ticker = 100;
        let before = t.mobs.list[&d].health;
        t.attack(a, d + 1 + part as i32);
        // Each hit gets its own invulnerability window.
        t.mobs.list.get_mut(&d).unwrap().invulnerable_time = 0;
        before - t.mobs.list[&d].health
    };
    // A bare hand does 1: the head takes it all, other parts a quarter plus up to 1.
    assert_eq!(hit(&mut t, dragon::part::HEAD), 1.0);
    assert_eq!(hit(&mut t, dragon::part::WING1), 1.25);
    // Out of reach: nothing.
    let p = t.players.get_mut(&a).unwrap();
    p.snap.pos.x = 300.0;
    let before = t.mobs.list[&d].health;
    t.attack(a, d + 1);
    assert_eq!(t.mobs.list[&d].health, before);
}

#[test]
fn killing_the_dragon_lights_the_portal_and_opens_a_gateway() {
    let (mut t, a, mut ra) = end_island("dragon-kill");
    let d = until_dragon(&mut t);
    let next_gateway = *t.fight.as_ref().unwrap().gateways.last().unwrap();
    drain(&mut ra);
    // Dying: a killing blow leaves it at 1 health in the dying phase.
    // Killed above the podium, so it dies there (not against a pillar, where its orbs
    // could burn in a crystal's fire).
    t.with_mob(d, |m, cx| {
        m.pos = [0.5, 80.0, 0.5];
        m.set_health(0.5);
        let b = m.b;
        b.handle_killing_blow(m, cx);
    });
    let m = &t.mobs.list[&d];
    assert_eq!((m.health, dragon::dragon(m).unwrap().phase), (1.0, Phase::Dying));
    // It flies down to the podium, then rises for 10 seconds dropping experience.
    let mut gone = false;
    for _ in 0..1500 {
        run(&mut t, 1);
        if !t.mobs.list.get(&d).is_some_and(|m| !m.removed) {
            gone = true;
            break;
        }
    }
    assert!(gone, "the dragon died: {:?}", t.mobs.list.get(&d).map(|m| (m.pos, m.health, dragon::dragon(m).unwrap().death_time)));
    let xp: u32 = t
        .entities
        .values()
        .filter_map(|e| match e.body {
            Body::Xp { value, count } => Some(value as u32 * count as u32),
            _ => None,
        })
        .sum();
    // Orbs that drifted to the player were picked up: they count too.
    let xp = xp + t.players[&a].xp_total as u32;
    assert_eq!(xp, 12000, "the first dragon is worth 12000 experience");
    let evs = drain(&mut ra);
    assert!(evs.iter().any(|e| matches!(**e, Event::GlobalLevelEvent { java: 1028, global: true, .. })), "the death roar carries");
    assert_eq!(evs.iter().filter(|e| matches!(***e, Event::LevelSound { name: "death", entity: "minecraft:ender_dragon", .. })).count(), 1, "Bedrock hears it once");
    let f = t.fight.as_ref().unwrap();
    assert!(f.killed && f.previously_killed);
    assert!(matches!(bar_ops(&evs).last(), Some(BossOp::Remove)), "the bar goes");
    // The exit portal is lit, the egg sits on top, and the next gateway opened.
    assert_eq!(t.bs([1, 60, 0]), st("end_portal", &[]));
    assert_eq!(t.bs([0, 64, 0]), st("dragon_egg", &[]));
    let a = 2.0 * (-std::f64::consts::PI + std::f64::consts::PI / 20.0 * next_gateway as f64);
    let g = [(96.0 * a.cos()).floor() as i32, 75, (96.0 * a.sin()).floor() as i32];
    assert_eq!(t.bs(g), st("end_gateway", &[]), "gateway {next_gateway} at {g:?}");
    assert!(!t.fight.as_ref().unwrap().gateways.contains(&next_gateway));
    assert_eq!(t.fight.as_ref().unwrap().gateways.len(), 19);

    // The saved fight remembers it, and a scan on load agrees.
    t.save_fight();
    let dir = Dim::End.folder(&t.world.dir);
    let root = crate::world::read_gzip_nbt(&dir.join("data/minecraft/ender_dragon_fight.dat")).unwrap();
    let c = root.compound("data").unwrap();
    assert_eq!(c.int("dragon_killed"), Some(1));
    assert_eq!(c.int("previously_killed"), Some(1));
}

#[test]
fn four_crystals_on_the_portal_bring_the_dragon_back() {
    let (mut t, a, mut ra) = end_island("dragon-respawn");
    let d = until_dragon(&mut t);
    let first = t.mobs.list[&d].uuid;
    t.fight_event(FightEvent::Killed { uuid: first });
    t.mobs.list.get_mut(&d).unwrap().removed = true;
    run(&mut t, 2);
    assert!(t.fight.as_ref().unwrap().killed);
    drain(&mut ra);
    // Crystals go on the portal's bedrock ring, one on each side.
    let crystal = crate::data::items::item_id("end_crystal").unwrap();
    let slot = t.players[&a].inv.selected;
    t.players.get_mut(&a).unwrap().inv.set(slot, ItemStack::new(crystal, 4));
    t.players.get_mut(&a).unwrap().gamemode = 0;
    for (i, at) in [[3, 60, 0], [-3, 60, 0], [0, 60, 3], [0, 60, -3]].into_iter().enumerate() {
        let s = t.bs(at);
        assert!(t.use_end_crystal(a, slot, at, s), "crystal {i}");
        assert_eq!(t.fight.as_ref().unwrap().stage.is_some(), i == 3, "the fourth starts it");
    }
    let s = t.bs([5, 60, 5]);
    assert!(!t.use_end_crystal(a, slot, [5, 60, 5], s), "not on end stone");
    assert!(t.players[&a].inv.slots[slot].is_empty(), "four crystals used");
    assert_eq!(t.bs([1, 60, 0]), ids::AIR, "the portal went out");
    assert_eq!(t.fight.as_ref().unwrap().respawn_crystals.len(), 4);
    // Then the summoning: the roar (heard within 64 blocks of 0 128 0), ten pillars rebuilt
    // one by one, and the dragon.
    let p = t.players.get_mut(&a).unwrap();
    (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z) = (0.5, 100.0, 5.5);
    let mut stages = vec![];
    let mut dragon = None;
    for _ in 0..700 {
        run(&mut t, 1);
        let f = t.fight.as_ref().unwrap();
        if stages.last() != Some(&f.stage) {
            stages.push(f.stage);
        }
        if f.stage.is_none() && !f.killed {
            dragon = f.dragon;
            break;
        }
    }
    assert_eq!(stages, vec![Some(Stage::PreparingToSummonPillars), Some(Stage::SummoningPillars), Some(Stage::SummoningDragon), None], "the stages in order");
    let u = dragon.expect("a new dragon");
    assert_ne!(u, first);
    assert!(t.mobs.list.values().any(|m| m.uuid == u && !m.removed && m.ty == mob_id::ENDER_DRAGON));
    let evs = drain(&mut ra);
    assert!(evs.iter().any(|e| matches!(**e, Event::GlobalLevelEvent { java: 3001, global: false, .. })), "the summoning roar");
    assert!(evs.iter().any(|e| matches!(**e, Event::LevelSound { name: "mad", pos: [0.0, 128.0, 0.0], .. })), "and Bedrock's");
    // The summoning crystals blew up; the pillars have their crystals back, which can be
    // broken now.
    let f = t.fight.as_ref().unwrap();
    assert!(t.mobs.list.values().all(|m| m.removed || !f.respawn_crystals.contains(&m.uuid)));
    let spikes = spikes_for_seed(t.world.seed());
    for s in &spikes {
        assert_eq!(t.bs([s.x, s.height - 1, s.z]), st("obsidian", &[]), "pillar at {} {}", s.x, s.z);
        let c =
            t.mobs.list.values().find(|m| {
                m.ty == mob_id::END_CRYSTAL && !m.removed && (m.pos[0] - (s.x as f64 + 0.5)).abs() < 0.1 && (m.pos[2] - (s.z as f64 + 0.5)).abs() < 0.1
            });
        let c = c.unwrap_or_else(|| panic!("a crystal on the pillar at {} {}", s.x, s.z));
        assert!(!c.invulnerable, "spike crystals can be broken after the respawn");
        assert_eq!(crate::game::mob::crystal::beam_target(c), None);
    }
    run(&mut t, 101);
    assert_eq!(t.fight.as_ref().unwrap().alive_crystals, 10);
}

#[test]
fn dragon_fireballs_leave_dragons_breath_to_bottle() {
    let (mut t, a, _ra) = end_island("dragon-breath");
    let d = until_dragon(&mut t);
    let (du, did) = (t.mobs.list[&d].uuid, d);
    // A fireball from the dragon falling onto the island.
    let mut ball = crate::game::mob::projectile::hurting_at(mob_id::DRAGON_FIREBALL, [10.5, 70.0, 10.5], [0.0, -1.0, 0.0]);
    crate::game::mob::projectile::set_owner(&mut ball, Some((did, du, false)));
    let id = t.add_mob(ball);
    let mut cloud = None;
    for _ in 0..80 {
        t.tick += 1;
        t.tick_projectiles();
        if let Some(c) = t.mobs.list.values().find(|m| m.ty == mob_id::AREA_EFFECT_CLOUD && !m.removed) {
            cloud = Some(c.id);
            break;
        }
    }
    let c = cloud.expect("the fireball burst into a cloud");
    assert!(t.mobs.list.get(&id).is_none_or(|m| m.removed), "the fireball is gone");
    let m = &t.mobs.list[&c];
    let cl = crate::game::mob::cloud::cloud(m).unwrap();
    assert_eq!((cl.duration, cl.owner), (600, Some(du)));
    assert!((crate::game::mob::cloud::radius(m) - 3.0).abs() < 1.0e-6);
    assert!((m.pos[1] - 61.0).abs() < 0.01, "on the ground: {:?}", m.pos);
    // A glass bottle near it fills with the dragon's breath and the cloud shrinks.
    let bottle = crate::data::items::item_id("glass_bottle").unwrap();
    let slot = t.players[&a].inv.selected;
    let p = t.players.get_mut(&a).unwrap();
    p.gamemode = 0;
    p.inv.set(slot, ItemStack::new(bottle, 2));
    (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z) = (11.0, 61.0, 11.0);
    t.use_item(a, 0);
    let breath = crate::data::items::item_id("dragon_breath").unwrap();
    let inv = &t.players[&a].inv;
    assert_eq!(inv.slots[slot].count, 1, "one bottle used");
    assert!(inv.slots.iter().any(|s| s.id == breath && s.count == 1), "a bottle of dragon's breath");
    assert!((crate::game::mob::cloud::radius(&t.mobs.list[&c]) - 2.5).abs() < 0.05);
}

#[test]
fn a_dragons_fireball_passes_its_own_body() {
    let (mut t, _a, _ra) = end_island("dragon-own-ball");
    let d = until_dragon(&mut t);
    let u = t.mobs.list[&d].uuid;
    // Past its body to the other side, inside the big box around it all: once its own and once nobody's.
    for (owner, passes) in [(Some((d, u, false)), true), (None, false)] {
        let body = dragon::dragon(&t.mobs.list[&d]).unwrap().parts[dragon::part::BODY];
        let mut ball = crate::game::mob::projectile::hurting_at(mob_id::DRAGON_FIREBALL, [body[0] + 5.0, body[1] + 1.0, body[2]], [-1.0, 0.0, 0.0]);
        crate::game::mob::projectile::set_owner(&mut ball, owner);
        let id = t.add_mob(ball);
        for _ in 0..8 {
            t.tick += 1;
            t.tick_projectiles();
        }
        assert_eq!(t.mobs.list.get(&id).is_some_and(|m| !m.removed), passes, "its own: {}", owner.is_some());
    }
}

#[test]
fn kill_command_removes_the_dragon_and_ends_the_fight() {
    let (mut t, _a, mut ra) = end_island("dragon-kill-cmd");
    let d = until_dragon(&mut t);
    drain(&mut ra);
    let out = t.console_command("execute in minecraft:the_end run kill @e[type=minecraft:ender_dragon]", false);
    assert!(out.iter().any(|l| l.contains("Killed")), "{out:?}");
    // `EnderDragon.kill`: gone at once, no dying phase and no experience.
    assert!(t.mobs.list.get(&d).is_none_or(|m| m.removed));
    run(&mut t, 2);
    assert!(t.entities.values().all(|e| !matches!(e.body, Body::Xp { .. })), "no experience");
    let f = t.fight.as_ref().unwrap();
    assert!(f.killed && f.previously_killed, "killed {} previously {}", f.killed, f.previously_killed);
    assert_eq!(t.bs([1, 60, 0]), st("end_portal", &[]));
    assert_eq!(t.bs([0, 64, 0]), st("dragon_egg", &[]));
    assert_eq!(f.gateways.len(), 19);
    // A crystal under /kill is just removed: no explosion.
    let c = t.mobs.list.values().find(|m| m.t.name == "end_crystal" && !m.removed).map(|m| (m.id, m.pos)).unwrap();
    drain(&mut ra);
    let line = format!("execute in minecraft:the_end run kill {}", t.mobs.list[&c.0].uuid);
    t.console_command(&line, false);
    assert!(t.mobs.list.get(&c.0).is_none_or(|m| m.removed));
    run(&mut t, 1);
    assert!(!drain(&mut ra).iter().any(|e| matches!(**e, Event::Explosion { .. })), "no blast");
}
