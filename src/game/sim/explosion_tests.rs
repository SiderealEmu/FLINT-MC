//! TNT and explosions on the flat test world (bedrock at y = -64, dirt, grass top at -61).

use super::brain_tests::nbt;
use super::environment_tests::join;
use super::explosion::Interaction;
use super::redstone_tests::{sim, stack};
use super::update::*;
use super::*;

fn name_at(s: &Sim, p: P) -> &'static str {
    registry().block_of(s.bs(p)).name
}

/// Game ticks as `run_tick` orders them: block ticks, then entities, then block entities.
fn step(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick_level();
        s.tick_entities();
        s.tick_pistons();
    }
}

/// Primed TNT: (id, fuse, owner).
fn primed(s: &Sim) -> Vec<(i32, i32, Option<i32>)> {
    let mut v: Vec<_> = s
        .entities
        .iter()
        .filter_map(|(&id, e)| match &e.body {
            Body::Tnt(t) => Some((id, t.fuse, s.tnt_owner(id))),
            _ => None,
        })
        .collect();
    v.sort_unstable();
    v
}

fn items(s: &Sim, name: &str) -> u32 {
    let id = crate::data::items::item_id(name).unwrap();
    s.entities
        .values()
        .filter_map(|e| match &e.body {
            Body::Item { stack, .. } if stack.id == id => Some(stack.count as u32),
            _ => None,
        })
        .sum()
}

fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

#[test]
fn flint_and_steel_lights_tnt_and_it_blows_up() {
    let mut s = sim("tnt_light");
    let p = [0, -60, 0];
    s.command_setblock(p, "tnt");
    let (id, mut rx) = join(&mut s, [4.5, -60.0, 0.5]);
    let sel = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(sel, stack("flint_and_steel", 1));
    let state = s.bs(p);
    assert!(s.light_tnt_with_item(id, sel, p, state));
    assert_eq!(name_at(&s, p), "air", "the block becomes the entity");
    let t = primed(&s);
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].1, t[0].2), (80, Some(id)), "80 ticks of fuse, lit by the player");
    assert_eq!(s.players[&id].inv.held().component("damage").and_then(|d| d.as_i64()), Some(1), "flint and steel wears");
    let e = &s.entities[&t[0].0];
    assert!(e.vel[1] > 0.19, "a small hop up");
    step(&mut s, 79);
    assert_eq!(primed(&s).len(), 1, "still fizzing after 79 ticks");
    drain(&mut rx);
    step(&mut s, 1);
    assert!(primed(&s).is_empty(), "gone at 80");
    assert_eq!(name_at(&s, [0, -61, 0]), "air", "the grass under it blew up");
    assert_eq!(name_at(&s, [0, -64, 0]), "bedrock");
    let h = s.players[&id].health;
    assert!(h < 20.0, "the player 4 blocks away got hurt (health {h})");
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(**e, Event::Explosion { radius, small: false, blocks, .. } if radius == 4.0 && blocks > 0)));
    assert!(evs.iter().any(|e| matches!(**e, Event::Impulse(v) if v[0] > 0.0)), "knocked away from the blast");
}

#[test]
fn adventurers_light_tnt_with_what_may_break_it() {
    let mut s = sim("tnt_adventure");
    let p = [0, -60, 0];
    s.command_setblock(p, "tnt");
    let (id, _rx) = join(&mut s, [4.5, -60.0, 0.5]);
    let sel = s.players[&id].inv.selected;
    let state = s.bs(p);
    for (names, lit) in [(None, false), (Some("minecraft:stone"), false), (Some("minecraft:tnt"), true)] {
        let mut lighter = stack("flint_and_steel", 1);
        if let Some(b) = names {
            let mut c = crate::nbt::Compound::new();
            c.insert("blocks", crate::nbt::Tag::String(b.into()));
            lighter.set_component("can_break", crate::nbt::Tag::Compound(c));
        }
        let pl = s.players.get_mut(&id).unwrap();
        pl.gamemode = 2;
        pl.inv.set(sel, lighter);
        assert!(s.light_tnt_with_item(id, sel, p, state), "the click is used up either way");
        assert_eq!((primed(&s).len() == 1, name_at(&s, p) == "air"), (lit, lit), "{names:?}");
    }
}

/// The block is asked first, unless who clicks sneaks: then the steel looks for a place for its fire.
#[test]
fn who_sneaks_does_not_light_tnt() {
    let mut s = sim("tnt_sneaking");
    let (tnt, floor) = ([0, -60, 0], [0, -61, 0]);
    s.command_setblock(tnt, "tnt");
    let (id, _rx) = join(&mut s, [2.5, -60.0, 0.5]);
    let sel = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(sel, stack("flint_and_steel", 1));
    s.use_item_on(id, 0, tnt[0], tnt[1], tnt[2], 0, [0.5, 0.0, 0.5], true);
    assert_eq!((name_at(&s, tnt), name_at(&s, floor)), ("tnt", "grass_block"), "there is no room for a fire below it");
    s.use_item_on(id, 0, tnt[0], tnt[1], tnt[2], 0, [0.5, 0.0, 0.5], false);
    assert_eq!((name_at(&s, tnt), primed(&s).len()), ("air", 1));
}

#[test]
fn tnt_stays_put_when_the_rule_says_so() {
    let mut s = sim("tnt_rule");
    s.rules.set("tnt_explodes", 0);
    let p = [0, -60, 0];
    s.command_setblock(p, "tnt");
    let (id, mut rx) = join(&mut s, [3.5, -60.0, 0.5]);
    let sel = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(sel, stack("flint_and_steel", 1));
    let state = s.bs(p);
    assert!(!s.light_tnt_with_item(id, sel, p, state), "the use passes on");
    assert_eq!(name_at(&s, p), "tnt");
    assert!(primed(&s).is_empty());
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::Message { overlay: true, .. })), "the disabled notice");
    // A redstone signal doesn't light it either.
    s.command_setblock([1, -60, 0], "redstone_block");
    step(&mut s, 2);
    assert_eq!(name_at(&s, p), "tnt");
}

#[test]
fn redstone_lights_tnt() {
    let mut s = sim("tnt_redstone");
    s.command_setblock([0, -60, 0], "tnt");
    s.command_setblock([1, -60, 0], "redstone_block");
    let t = primed(&s);
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].1, t[0].2), (80, None));
    assert_eq!(name_at(&s, [0, -60, 0]), "air");
}

#[test]
fn obsidian_and_water_hold_back_the_blast() {
    let mut s = sim("tnt_resist");
    s.command_setblock([2, -60, 0], "obsidian");
    s.command_setblock([0, -60, 2], "stone");
    s.explode([0.5, -60.0, 0.5], 4.0, false, Interaction::Tnt, None, None);
    assert_eq!(name_at(&s, [2, -60, 0]), "obsidian");
    assert_eq!(name_at(&s, [0, -60, 2]), "air", "stone two blocks away breaks");
    assert_eq!(name_at(&s, [0, -61, 0]), "air");
    // Inside water nothing breaks (fluids resist like 100).
    s.command_setblock([10, -60, 10], "water");
    s.explode([10.5, -59.9, 10.5], 4.0, false, Interaction::Tnt, None, None);
    assert_eq!(name_at(&s, [10, -61, 10]), "grass_block");
    assert_eq!(name_at(&s, [11, -60, 10]), "air");
    // A blast that keeps blocks breaks nothing.
    s.explode([-10.5, -60.0, -10.5], 4.0, false, Interaction::None, None, None);
    assert_eq!(name_at(&s, [-11, -61, -11]), "grass_block");
}

#[test]
fn tnt_in_the_blast_gets_a_short_fuse() {
    let mut s = sim("tnt_chain");
    s.command_setblock([0, -60, 0], "tnt");
    s.command_setblock([2, -60, 0], "tnt");
    assert!(s.prime_tnt([0, -60, 0], None));
    s.set_block_flags([0, -60, 0], ids::AIR, fl::ALL);
    step(&mut s, 80);
    let t = primed(&s);
    assert_eq!(t.len(), 1, "the second TNT lit");
    assert!((10..=29).contains(&t[0].1), "short fuse {}", t[0].1);
    assert_eq!(name_at(&s, [2, -60, 0]), "air");
}

#[test]
fn blown_up_blocks_drop_unless_they_decay() {
    for decay in [false, true] {
        let mut s = sim(if decay { "tnt_decay" } else { "tnt_nodecay" });
        s.rules.set("tnt_explosion_drop_decay", decay as i32);
        let before: Vec<(P, u16)> = (-6..=6).flat_map(|x| (-64..=-56).flat_map(move |y| (-6..=6).map(move |z| [x, y, z]))).map(|p| (p, s.bs(p))).collect();
        s.explode([0.5, -60.0, 0.5], 4.0, false, Interaction::Tnt, None, None);
        let broken = before.iter().filter(|(p, st)| !registry().info(*st).has(flag::AIR) && registry().info(s.bs(*p)).has(flag::AIR)).count() as u32;
        assert!(broken > 20, "a crater ({broken} blocks)");
        let dirt = items(&s, "dirt");
        if decay {
            assert!(dirt < broken, "with decay some drops are lost ({dirt} of {broken})");
            assert!(dirt > 0);
        } else {
            assert_eq!(dirt, broken, "every block drops");
        }
    }
}

#[test]
fn explosions_hurt_by_difficulty() {
    let mut hurt = Vec::new();
    for difficulty in 0..=3u8 {
        let mut s = sim(&format!("tnt_diff{difficulty}"));
        s.s.difficulty = difficulty;
        let (id, _rx) = join(&mut s, [3.5, -60.0, 0.5]);
        s.explode([0.5, -60.0, 0.5], 4.0, false, Interaction::None, None, None);
        hurt.push(20.0 - s.players[&id].health);
    }
    assert_eq!(hurt[0], 0.0, "peaceful");
    assert!(hurt[1] > 0.0 && hurt[1] < hurt[2], "easy is softer {hurt:?}");
    assert!((hurt[3] - hurt[2] * 1.5).abs() < 0.6 || hurt[3] >= 19.0, "hard is 1.5x {hurt:?}");
}

#[test]
fn explosions_hurt_mobs_and_destroy_items() {
    let mut s = sim("tnt_entities");
    let pig = s.summon("pig", [2.5, -60.0, 0.5]).unwrap();
    let item = s.spawn_entity([1.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: stack("dirt", 1), pickup_delay: 0 });
    let star = s.spawn_entity([-0.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: stack("nether_star", 1), pickup_delay: 0 });
    s.explode([0.5, -60.0, 0.5], 4.0, false, Interaction::None, None, None);
    assert!(!s.entities.contains_key(&item), "the dirt item is destroyed");
    assert!(s.entities.contains_key(&star), "nether stars resist explosions");
    assert!(s.entities[&star].vel[0] < 0.0, "but get pushed");
    let m = &s.mobs.list[&pig];
    assert!(m.health < 10.0 || !m.alive(), "the pig got hurt ({})", m.health);
}

#[test]
fn unstable_tnt_lights_when_broken() {
    let mut s = sim("tnt_unstable");
    s.command_setblock([0, -60, 0], "tnt[unstable=true]");
    let (id, _rx) = join(&mut s, [2.5, -60.0, 0.5]);
    s.destroy_block(id, 0, -60, 0);
    assert_eq!(primed(&s).len(), 1);
    assert_eq!(items(&s, "tnt"), 0, "unstable TNT drops nothing");
}

#[test]
fn blasts_push_only_what_moves_by_itself() {
    let mut s = sim("tnt_riders");
    s.s.difficulty = 0;
    let (id, mut rx) = join(&mut s, [2.5, -60.0, 0.5]);
    let boat = s.summon("oak_boat", [2.5, -60.0, 0.5]).unwrap();
    let blast = |s: &mut Sim| s.explode_as([0.5, -60.0, 0.5], 1.5, false, Interaction::None, None, None, Blast::WindCharge);
    let pushes = |rx: &mut _| -> (bool, bool) {
        let evs = drain(rx);
        (evs.iter().any(|e| matches!(**e, Event::Impulse(_))), evs.iter().any(|e| matches!(**e, Event::MountImpulse { id, push, .. } if id == boat && push[0] > 0.0)))
    };
    blast(&mut s);
    assert_eq!(pushes(&mut rx), (true, false), "who stands is pushed, a boat nobody steers moves itself");
    assert!(s.mobs.list[&boat].vel[0] > 0.0);
    s.mobs.list.get_mut(&boat).unwrap().vel = [0.0; 3];
    assert!(s.start_riding(id, boat, true));
    s.refresh_steering(id);
    drain(&mut rx);
    blast(&mut s);
    assert_eq!(pushes(&mut rx), (false, true), "the rider's client moves its boat");
    assert_eq!(s.mobs.list[&boat].vel[0], 0.0);

    // Armour against blasts holds a mob in place, too.
    // (Read from data: one in 400 of the others comes on a chicken, which is pushed in its place.)
    let mut grown = crate::nbt::Compound::new();
    grown.insert("IsBaby", crate::nbt::Tag::Byte(0));
    let zombies = [3.5, -2.5].map(|z| s.summon_nbt("zombie", [0.5, -60.0, z], &grown).unwrap());
    s.mobs.list.get_mut(&zombies[0]).unwrap().attrs.set_base(super::attribute::EXPLOSION_KNOCKBACK_RESISTANCE, 1.0);
    for z in zombies {
        s.mobs.list.get_mut(&z).unwrap().vel = [0.0; 3];
    }
    s.explode([0.5, -60.0, 0.5], 4.0, false, Interaction::None, None, None);
    assert_eq!(s.mobs.list[&zombies[0]].vel[2], 0.0);
    assert!(s.mobs.list[&zombies[1]].vel[2] < 0.0);
}

#[test]
fn blasts_spare_the_team_and_take_over_fireballs() {
    let mut s = sim("tnt_teams");
    let creeper = s.summon("creeper", [0.5, -60.0, 0.5]).unwrap();
    let pigs = [s.summon("pig", [2.5, -60.0, 0.5]).unwrap(), s.summon("pig", [-1.5, -60.0, 0.5]).unwrap()];
    let ball = s.summon("fireball", [0.5, -58.0, 0.5]).unwrap();
    let uuid = |s: &Sim, id: i32| s.mobs.list[&id].uuid;
    for line in [
        "team add red".to_string(),
        "team modify red friendlyFire false".to_string(),
        format!("team join red {}", uuid(&s, creeper)),
        format!("team join red {}", uuid(&s, pigs[0])),
    ] {
        s.console_command(&line, false);
    }
    s.explode([0.5, -60.0, 0.5], 2.0, false, Interaction::None, Some(creeper), Some(creeper));
    assert_eq!(s.mobs.list[&pigs[0]].health, 10.0, "one of the creeper's team");
    assert!(s.mobs.list[&pigs[1]].health < 10.0);
    assert_eq!(crate::game::mob::projectile::proj(&s.mobs.list[&ball]).unwrap().owner, Some(uuid(&s, creeper)));
}

/// Whoever is hurt is told what hit; the freshly dead are thrown about, and nobody whose body is
/// gone hears of a blast.
#[test]
fn blasts_are_told_to_those_who_are_there() {
    let mut s = sim("blast-told");
    let at = [0.5, -60.0, 0.5];
    let (p, mut rx) = join(&mut s, at);
    let blast = |s: &mut Sim| s.explode([2.5, -60.0, 0.5], 4.0, false, Interaction::None, Some(77), None);
    let mut told = |s: &mut Sim| {
        blast(s);
        let all = drain(&mut rx);
        let hurt = all.iter().find_map(|e| if let Event::Hurt { attacker, direct, from, .. } = &**e { Some((*attacker, *direct, *from)) } else { None });
        let has = |f: fn(&Event) -> bool| all.iter().any(|e| f(e));
        (hurt, has(|e| matches!(e, Event::Impulse(_))), has(|e| matches!(e, Event::Explosion { .. })))
    };
    s.players.get_mut(&p).unwrap().health = 1.0;
    assert_eq!(told(&mut s), (Some((None, Some(77), None)), true, true));
    assert!(s.players[&p].dead);
    assert_eq!(told(&mut s), (None, true, true));
    s.players.get_mut(&p).unwrap().death_ticks = 20;
    assert_eq!(told(&mut s), (None, false, false));
}

#[test]
fn silent_ones_blow_up_without_a_sound() {
    for silent in [false, true] {
        let mut s = sim("silent_blasts");
        let (_id, mut rx) = join(&mut s, [20.5, -60.0, 0.5]);
        for (ty, how) in [
            ("creeper", "ignited:1b,Fuse:1s"),
            ("tnt", "fuse:1"),
            ("tnt_minecart", "fuse:1"),
            ("fireball", "Motion:[0.0,-1.0,0.0]"),
            ("wither_skull", "Motion:[0.0,-1.0,0.0]"),
            ("wind_charge", "Motion:[0.0,-1.0,0.0]"),
        ] {
            drain(&mut rx);
            let data = nbt(&format!("{{Silent:{}b,{how}}}", silent as u8));
            s.summon_nbt(ty, [0.5, -58.0, 0.5], &data).unwrap();
            (0..40).for_each(|_| s.run_tick());
            let blasts: Vec<bool> = drain(&mut rx).iter().filter_map(|e| if let Event::Explosion { silent, .. } = **e { Some(silent) } else { None }).collect();
            assert_eq!(blasts, [silent], "{ty}");
        }
    }
}

/// `spawnAfterBreak`: an ore that breaks without a tool leaves its experience, in a blast only if a player is
/// behind it, and a crystal's is nobody's.
#[test]
fn broken_ores_leave_experience() {
    let mut s = sim("blast-experience");
    let (id, _rx) = join(&mut s, [20.5, -60.0, 20.5]);
    let orbs = |s: &mut Sim| {
        let all: Vec<i32> = s.entities.iter().filter(|(_, e)| matches!(e.body, Body::Xp { .. })).map(|(&id, _)| id).collect();
        all.iter().for_each(|id| drop(s.entities.remove(id)));
        !all.is_empty()
    };
    let ores = |s: &mut Sim| s.console_command("fill 0 -60 0 2 -60 2 diamond_ore", false);
    ores(&mut s);
    s.console_command("fill 0 -60 0 2 -60 2 air destroy", false);
    assert!(orbs(&mut s), "broken by a command");
    for (source, by, some) in [(None, None, false), (Some(id), Some(id), true)] {
        ores(&mut s);
        s.explode([1.5, -58.5, 1.5], 6.0, false, Interaction::Block, source, by);
        assert_eq!((name_at(&s, [1, -60, 1]), orbs(&mut s)), ("air", some), "{by:?}");
    }
    ores(&mut s);
    let crystal = s.summon("end_crystal", [1.5, -58.5, 1.5]).unwrap();
    s.hurt_mob(crystal, 1.0, DamageKind::PlayerAttack, Some(id));
    step(&mut s, 2);
    assert_eq!((name_at(&s, [1, -60, 1]), orbs(&mut s)), ("air", false), "a crystal somebody broke");
}

/// A blast that lights fires does so on what fills its block to the eye, not on glass, barriers and the like (`isSolidRender`).
#[test]
fn a_blast_lights_no_fire_on_what_one_sees_through() {
    let mut s = sim("blast-fire");
    // (Every third place catches fire, by chance: of many blasts together enough always do.)
    let mut fires = |floor: &str| {
        let ground = || (-5..=5).flat_map(|x| (-5..=5).map(move |z| [x, -60, z]));
        ground().for_each(|p| s.command_setblock(rel(p, DOWN), floor));
        let blast = |_| {
            ground().for_each(|p| s.command_setblock(p, "air"));
            s.explode([0.5, -59.9, 0.5], 2.0, true, Interaction::Block, None, None);
            ground().filter(|&p| name_at(&s, p) == "fire").count()
        };
        (0..20).map(blast).sum::<usize>()
    };
    assert!(fires("bedrock") > 100);
    assert_eq!(fires("barrier"), 0);
}
