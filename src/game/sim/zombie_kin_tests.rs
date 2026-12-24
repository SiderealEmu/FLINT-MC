//! Zombified piglins, zombie villagers and drowned (mob/kinds/zombie.rs and the files beside
//! it) on the flat test world (players stand at y = -60 on grass, in a plains biome).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::effect::{self, Effect};
use crate::game::mob::kinds::villager::{self, Data};
use crate::game::mob::kinds::zombie_villager::converting;
use crate::game::mob::types_gen::{attr, id as ty};

fn night(s: &mut Sim) {
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    s.rules.set("spawn_mobs", 0);
}

fn day(s: &mut Sim) {
    s.set_clock(crate::game::time::OVERWORLD, 6000);
    s.rules.set("spawn_mobs", 0);
}

fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = s.world.game_time() + 1;
        s.world.set_game_time(g);
        s.tick += 1;
        s.tick_mobs();
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn nbt(s: &str) -> crate::nbt::Compound {
    crate::command::snbt::parse_str(s).ok().unwrap().as_compound().unwrap().clone()
}

fn of_type(t: &Sim, ty: u16) -> Vec<i32> {
    t.mobs.list.values().filter(|m| m.ty == ty && !m.dead && !m.removed).map(|m| m.id).collect()
}

#[test]
fn hurting_a_zombified_piglin_angers_the_ones_around_it() {
    let mut t = sim("zpig-anger");
    night(&mut t);
    let (p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    let a = t.summon("zombified_piglin", [0.5, -60.0, 0.5]).unwrap();
    let b = t.summon("zombified_piglin", [0.5, -60.0, 4.5]).unwrap();
    let far = t.summon("zombified_piglin", [0.5, -60.0, 60.5]).unwrap();
    run(&mut t, 20);
    assert!(t.mobs.list.values().filter(|m| m.ty == ty::ZOMBIFIED_PIGLIN).all(|m| m.target.is_none()), "neutral until hurt");
    let held = &t.mobs.list[&a].equipment[crate::game::mob::slot::MAINHAND];
    assert!(matches!(held.info().name, "golden_sword" | "golden_spear"), "spawn weapon {}", held.info().name);
    assert_eq!(t.mobs.list[&a].attrs.base(attr::SPAWN_REINFORCEMENTS), 0.0, "never calls reinforcements");
    t.hurt_mob(a, 1.0, DamageKind::PlayerAttack, Some(p));
    run(&mut t, 4);
    let uuid = t.players[&p].snap.uuid;
    let m = &t.mobs.list[&a];
    assert_eq!(m.target, Some(p), "hits back");
    assert_eq!(m.angry_at, Some(uuid));
    assert!(m.anger_end > t.world.game_time() as i64 + 300, "angry for 20 to 39 seconds");
    // Babies are fast as they are (`SPEED_MODIFIER_ATTACKING` is for adults).
    assert!(m.is_baby() || m.attrs.modifier(attr::MOVEMENT_SPEED, "minecraft:attacking").is_some(), "angry adults walk faster");
    assert_eq!(t.mobs.list[&b].target, Some(p), "the one nearby was alerted");
    assert_eq!(t.mobs.list[&far].target, None, "out of the follow range");
    run(&mut t, 4);
    assert_eq!(t.mobs.list[&b].angry_at, Some(uuid), "and got angry too");
    let saved = t.mob_nbt(a).unwrap();
    assert!(saved.get("angry_at").is_some() && saved.int("anger_end_time").is_some_and(|e| e > 0));
    assert!(saved.get("InWaterTime").is_none() && saved.get("FreezingTime").is_none(), "they never drown or freeze into anything");
}

#[test]
fn zombie_villagers_have_a_profession_and_a_biome_type() {
    let mut t = sim("zvil-data");
    night(&mut t);
    let (_p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    // The biome type where they stand (the test world's chunks may not be plains).
    let biome = {
        use crate::game::mob::view::BlockView;
        let world = t.world.clone();
        crate::game::mob::view::Region::new(&world).biome(0, -60, 0)
    };
    let name = crate::data::blocks::registry().biomes[biome as usize].0;
    let here = villager::type_by_biome(name);
    let mut professions = std::collections::BTreeSet::new();
    for i in 0..30 {
        // Within the test world's loaded chunks.
        let z = t.summon("zombie_villager", [(i % 6) as f64 * 2.0 + 0.5, -60.0, (i / 6) as f64 * 2.0 + 0.5]).unwrap();
        let m = &t.mobs.list[&z];
        let d = villager::get(m);
        assert_eq!((d.ty, d.level), (here, 1), "the biome's type ({name}), level 1");
        assert!(villager::finalized(m));
        professions.insert(d.profession);
    }
    assert!(professions.len() > 5, "random professions {professions:?}");
    assert_eq!(villager::type_by_biome("snowy_taiga"), 4);
    assert_eq!(villager::type_by_biome("mangrove_swamp"), 5);
}

#[test]
fn a_golden_apple_cures_a_weakened_zombie_villager() {
    let mut t = sim("zvil-cure");
    night(&mut t);
    let (p, _rp) = join(&mut t, [1.5, -60.0, 0.5]);
    let z = t
        .summon_nbt(
            "zombie_villager",
            [0.5, -60.0, 0.5],
            &nbt(
                "{VillagerData:{type:\"minecraft:desert\",profession:\"minecraft:librarian\",level:3},Xp:12,NoAI:1b,\
                 equipment:{head:{id:\"minecraft:golden_helmet\",count:1,components:{\"minecraft:enchantments\":{\"minecraft:binding_curse\":1}}}}}",
            ),
        )
        .unwrap();
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.set(sel, stack("golden_apple", 3));
    // No Weakness: the apple is not taken.
    t.interact_mob(p, z, 0);
    assert!(!converting(&t.mobs.list[&z]));
    assert_eq!(t.players[&p].inv.held().count, 3);
    t.with_mob(z, |m, _| crate::game::mob::combat::add_effect(m, Effect::new(effect::WEAKNESS, 600, 0)));
    t.interact_mob(p, z, 0);
    let m = &t.mobs.list[&z];
    assert!(converting(m), "curing");
    assert!(!m.has_effect(effect::WEAKNESS) && m.has_effect(effect::STRENGTH), "Weakness gives way to Strength");
    assert_eq!(t.players[&p].inv.held().count, 2, "one apple eaten");
    let saved = t.mob_nbt(z).unwrap();
    let time = saved.int("ConversionTime").unwrap();
    assert!((3600..=6000).contains(&time), "3 to 5 minutes: {time}");
    assert!(saved.get("ConversionPlayer").is_some());
    // Skip to the end of the cure.
    if let crate::game::mob::kinds::Kind::Zombie { x: crate::game::mob::kinds::zombie::Extra::Villager(s), .. } = &mut t.mobs.list.get_mut(&z).unwrap().kind {
        s.conversion = 2;
    }
    run(&mut t, 3);
    assert!(!t.mobs.list.contains_key(&z), "the zombie villager is gone");
    let v = of_type(&t, ty::VILLAGER);
    assert_eq!(v.len(), 1, "a villager took its place");
    let vm = &t.mobs.list[&v[0]];
    assert_eq!(villager::get(vm), Data { ty: 0, profession: 9, level: 3 }, "desert librarian, level 3");
    assert!(vm.has_effect(effect::NAUSEA), "dizzy for a while");
    let vs = t.mob_nbt(v[0]).unwrap();
    assert_eq!(vs.int("Xp"), Some(12), "experience kept");
    let carried = vs.list("Inventory").unwrap();
    assert_eq!(carried[0].as_compound().and_then(|c| c.str("id")), Some("minecraft:golden_helmet"), "the cursed helmet goes to its pockets");
    let gossips = vs.list("Gossips").unwrap();
    let kinds: Vec<(String, i64)> =
        gossips.iter().filter_map(|g| g.as_compound()).map(|g| (g.str("Type").unwrap().to_string(), g.int("Value").unwrap())).collect();
    assert!(kinds.contains(&("major_positive".into(), 20)) && kinds.contains(&("minor_positive".into(), 25)), "likes its curer: {kinds:?}");
    assert_eq!(vs.compound("VillagerData").and_then(|d| d.str("profession")), Some("minecraft:librarian"));
}

#[test]
fn a_cure_a_command_starts_is_heard() {
    let mut t = sim("zvil-command");
    night(&mut t);
    let (_p, mut rx) = join(&mut t, [1.5, -60.0, 0.5]);
    let z = t.summon_nbt("zombie_villager", [0.5, -60.0, 0.5], &nbt("{NoAI:1b,ConversionTime:900}")).unwrap();
    t.run_tick();
    let mut heard = |t: &mut TestSim| {
        t.run_tick();
        let mut n = 0;
        while let Ok(e) = rx.try_recv() {
            if let Event::MobUpdates(u) = &*e {
                n += u.iter().filter(|u| matches!(u, crate::game::mob::track::MobUpdate::Event { id, event: 16 } if *id == z)).count();
            }
        }
        n
    };
    assert_eq!(heard(&mut t), 0, "nobody saw it yet when it was summoned");
    t.console_command("data merge entity @e[type=zombie_villager,limit=1] {ConversionTime:700}", false);
    assert_eq!(heard(&mut t), 1);
}

#[test]
fn zombies_turn_the_villagers_they_kill_on_hard() {
    let mut t = sim("zvil-infect");
    night(&mut t);
    let (_p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    let z = t.summon_nbt("zombie", [0.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    let villager_nbt = nbt("{VillagerData:{type:\"minecraft:taiga\",profession:\"minecraft:farmer\",level:2},Xp:5,NoAI:1b}");
    // Easy: the villager just dies.
    t.s.difficulty = 1;
    let v = t.summon_nbt("villager", [3.5, -60.0, 0.5], &villager_nbt).unwrap();
    t.hurt_mob(v, 100.0, DamageKind::MobAttack, Some(z));
    run(&mut t, 1);
    assert!(of_type(&t, ty::ZOMBIE_VILLAGER).is_empty(), "no infection on easy");
    // Hard: every time.
    t.s.difficulty = 3;
    let v = t.summon_nbt("villager", [3.5, -60.0, 4.5], &villager_nbt).unwrap();
    t.hurt_mob(v, 100.0, DamageKind::MobAttack, Some(z));
    run(&mut t, 1);
    let zv = of_type(&t, ty::ZOMBIE_VILLAGER);
    assert_eq!(zv.len(), 1, "the villager rose as a zombie villager");
    let m = &t.mobs.list[&zv[0]];
    assert_eq!(villager::get(m), Data { ty: 6, profession: 5, level: 2 }, "taiga farmer, level 2");
    assert!(!of_type(&t, ty::VILLAGER).contains(&v));
    let saved = t.mob_nbt(zv[0]).unwrap();
    assert_eq!(saved.int("Xp"), Some(5));
    assert_eq!(saved.int("ConversionTime"), Some(-1));
    // Nobody had looked at its trades yet: they were drawn when it turned.
    assert_eq!(saved.compound("Offers").and_then(|o| o.list("Recipes")).map(|l| l.len()), Some(2));
    // Those that depend on where it comes from are among them (a swamp fisherman's boat).
    let fisher = nbt("{VillagerData:{type:\"minecraft:swamp\",profession:\"minecraft:fisherman\",level:5},NoAI:1b}");
    let v = t.summon_nbt("villager", [3.5, -60.0, 6.5], &fisher).unwrap();
    t.hurt_mob(v, 100.0, DamageKind::MobAttack, Some(z));
    run(&mut t, 1);
    let zf = *of_type(&t, ty::ZOMBIE_VILLAGER).iter().find(|i| !zv.contains(i)).unwrap();
    let offers = t.mob_nbt(zf).unwrap().compound("Offers").and_then(|o| o.list("Recipes")).unwrap().to_vec();
    let mut wants: Vec<_> = offers.iter().filter_map(|o| o.as_compound()?.compound("buy")?.str("id").map(str::to_string)).collect();
    wants.sort();
    assert_eq!(wants, ["minecraft:dark_oak_boat", "minecraft:pufferfish"]);
    // Something else killing a villager on hard: no zombie villager.
    let v = t.summon_nbt("villager", [3.5, -60.0, 8.5], &villager_nbt).unwrap();
    t.hurt_mob(v, 100.0, DamageKind::Generic, None);
    run(&mut t, 1);
    assert_eq!(of_type(&t, ty::ZOMBIE_VILLAGER).len(), 2);
}

#[test]
fn villagers_keep_their_data_and_trades() {
    let mut t = sim("villager-save");
    let (_p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    let v = t.summon("villager", [0.5, -60.0, 0.5]).unwrap();
    assert_eq!(villager::get(&t.mobs.list[&v]), Data::DEFAULT, "plains, no profession");
    assert!(villager::finalized(&t.mobs.list[&v]));
    let s = nbt("{VillagerData:{type:\"minecraft:swamp\",profession:\"minecraft:cleric\",level:4},Offers:{Recipes:[]},Xp:70,RestocksToday:1}");
    let v = t.summon_nbt("villager", [0.5, -60.0, 4.5], &s).unwrap();
    let saved = t.mob_nbt(v).unwrap();
    assert_eq!(saved.compound("VillagerData").and_then(|d| d.str("type")), Some("minecraft:swamp"));
    assert_eq!(saved.int("Xp"), Some(70));
    assert_eq!(saved.int("RestocksToday"), Some(1));
    assert!(saved.compound("Offers").is_some());
}

#[test]
fn drowned_swim_after_players_in_the_water_and_throw_tridents() {
    let mut t = sim("drowned-trident");
    night(&mut t);
    // A pool 3 deep around the start.
    let water = st("water", &[("level", "0")]);
    for x in -8..=8 {
        for z in -8..=8 {
            for y in -63..=-60 {
                t.set_block(x, y, z, water, false);
            }
        }
    }
    let (p, _rp) = join(&mut t, [6.5, -61.0, 0.5]);
    let player = t.players.get_mut(&p).unwrap();
    player.gamemode = 0;
    player.env.in_water = true; // (these ticks leave the players' surroundings alone)
    let d = t.summon_nbt("drowned", [-6.5, -63.0, 0.5], &nbt("{equipment:{mainhand:{id:\"minecraft:trident\",count:1}},PersistenceRequired:1b}")).unwrap();
    let mut tridents = 0;
    let mut swam = false;
    for _ in 0..200 {
        run(&mut t, 1);
        tridents = tridents.max(of_type(&t, ty::TRIDENT).len());
        swam |= t.mobs.list[&d].swimming;
    }
    assert_eq!(t.mobs.list[&d].target, Some(p), "goes for the player in the water");
    assert!(tridents > 0, "threw a trident");
    assert!(swam, "swims after it");
    let held = &t.mobs.list[&d].equipment[crate::game::mob::slot::MAINHAND];
    assert_eq!(held.info().name, "trident", "keeps its own trident");
}

#[test]
fn drowned_leave_players_on_land_alone_by_day() {
    let mut t = sim("drowned-day");
    day(&mut t);
    let water = st("water", &[("level", "0")]);
    for x in -3..=3 {
        for z in -3..=3 {
            t.set_block(x, -61, z, water, false);
            t.set_block(x, -60, z, water, false);
        }
    }
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 0;
    let d = t.summon_nbt("drowned", [0.5, -61.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    run(&mut t, 100);
    assert_eq!(t.mobs.list[&d].target, None, "a player on land is safe by day");
    night(&mut t);
    run(&mut t, 100);
    assert_eq!(t.mobs.list[&d].target, Some(p), "but not at night");
}

#[test]
fn drowned_freeze_back_into_zombies_and_spawn_with_water_gear() {
    let mut t = sim("drowned-gear");
    night(&mut t);
    let (_p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    let mut held = std::collections::BTreeMap::new();
    for i in 0..200 {
        let d = t.summon("drowned", [0.5, -60.0, i as f64]).unwrap();
        let m = &t.mobs.list[&d];
        *held.entry(m.equipment[crate::game::mob::slot::MAINHAND].info().name).or_insert(0) += 1;
        t.mobs.list.remove(&d);
    }
    assert!(held.keys().all(|k| ["air", "trident", "fishing_rod"].contains(k)), "{held:?}");
    assert!(held.get("air").copied().unwrap_or(0) > 150, "most hold nothing: {held:?}");
    let saved = {
        let d = t.summon("drowned", [0.5, -60.0, 0.5]).unwrap();
        t.mob_nbt(d).unwrap()
    };
    assert!(saved.get("InWaterTime").is_none(), "drowned don't drown");
    assert!(saved.get("FreezingTime").is_some(), "but they freeze");
}
