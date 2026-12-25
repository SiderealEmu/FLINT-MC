//! Mob spawners on the flat test world (grass top at y = -61, players stand at y = -60).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, stack};
use super::update::*;
use super::*;
use crate::game::mob::types_gen::id as ty;
use crate::nbt::{Compound, Tag};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const P: P = [0, -60, 0];

fn nbt(s: &str) -> Compound {
    crate::command::snbt::parse_str(s).ok().unwrap().as_compound().unwrap().clone()
}

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        out.push(e);
    }
    out
}

/// One game tick of what a spawner needs: scheduled ticks and block events, then the
/// block entities.
fn step(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_level();
        s.refresh_tickers();
        s.tick_machines();
        s.flush();
    }
}

/// A test world at noon with a player five blocks from a spawner holding `data`.
fn with_spawner(name: &str, data: &str) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    s.set_clock(crate::game::time::OVERWORLD, 6000);
    s.rules.set("spawn_mobs", 0);
    let (id, rx) = join(&mut s, [5.5, -60.0, 0.5]);
    s.command_setblock(P, "spawner");
    if !data.is_empty() {
        s.world.set_block_entity(P[0], P[1], P[2], "mob_spawner", nbt(data));
    }
    (s, id, rx)
}

fn of_type(s: &Sim, t: u16) -> Vec<i32> {
    s.mobs.list.values().filter(|m| m.ty == t && !m.removed).map(|m| m.id).collect()
}

fn delay(s: &Sim) -> i32 {
    s.eng.spawners.delay_at(P).expect("a working spawner")
}

fn saved(s: &Sim) -> Compound {
    s.world.block_entity(P[0], P[1], P[2]).expect("block entity")
}

/// Any light will do, so a test does not depend on the time of day.
const ANY_LIGHT: &str = "custom_spawn_rules:{block_light_limit:[0,15],sky_light_limit:[0,15]}";

#[test]
fn spawner_counts_down_then_makes_mobs() {
    let (mut s, _id, mut rx) = with_spawner("spawner-pigs", "{Delay:5s,SpawnData:{entity:{id:\"minecraft:pig\"}},SpawnPotentials:[]}");
    step(&mut s, 5);
    assert_eq!(delay(&s), 0, "five ticks of counting down");
    assert!(of_type(&s, ty::PIG).is_empty());
    // A round only makes a pig where one fits and may stand (on the grass, in daylight);
    // rounds that make nothing try again the next tick.
    let mut ticks = 0;
    while of_type(&s, ty::PIG).is_empty() && ticks < 200 {
        step(&mut s, 1);
        ticks += 1;
    }
    let pigs = of_type(&s, ty::PIG);
    assert!(!pigs.is_empty() && pigs.len() <= 4, "one round of up to four: {}", pigs.len());
    for id in &pigs {
        let m = &s.mobs.list[id];
        assert!((m.pos[0] - 0.5).abs() <= 4.0 && (m.pos[2] - 0.5).abs() <= 4.0 && m.pos[1] == -60.0, "around the spawner, on the ground: {:?}", m.pos);
        assert_eq!(m.spawn_reason, crate::game::mob::SpawnReason::Spawner);
    }
    assert!((200..800).contains(&delay(&s)), "the next round is 10 to 40 seconds away: {}", delay(&s));
    step(&mut s, 1);
    let events = drain(&mut rx);
    let flames = events.iter().filter(|e| matches!(&***e, Event::LevelEvent { java: 2004, x: 0, y: -60, z: 0, .. })).count();
    assert_eq!(flames, pigs.len(), "smoke and flames at the spawner for each mob");
    let bedrock = events.iter().filter(|e| matches!(&***e, Event::BedrockLevelEvent { id: 2004, pos: [0.0, -60.0, 0.0], data: 257 })).count();
    assert_eq!(bedrock, pigs.len(), "Bedrock's tell the size of the mob");
    assert!(events.iter().any(|e| matches!(&**e, Event::BlockAction { x: 0, y: -60, z: 0, action: 1, param: 0, .. })), "clients restart their countdown");
    let poofs: Vec<i32> = events
        .iter()
        .filter_map(|e| match &**e {
            Event::MobUpdates(u) => Some(u.iter().filter_map(|u| match u {
                crate::game::mob::track::MobUpdate::Event { id, event: 20 } => Some(*id),
                _ => None,
            })),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(poofs, pigs, "each new mob puffs");
}

#[test]
fn spawner_waits_for_a_player_and_the_game_rule() {
    let (mut s, id, _rx) = with_spawner("spawner-idle", &format!("{{Delay:3s,SpawnData:{{entity:{{id:\"minecraft:zombie\"}},{ANY_LIGHT}}}}}"));
    // Seventeen blocks away is out of range.
    s.players.get_mut(&id).unwrap().snap.pos.x = 17.6;
    step(&mut s, 10);
    assert_eq!(delay(&s), 3);
    // A spectator in range does not count either.
    s.players.get_mut(&id).unwrap().snap.pos.x = 5.5;
    s.players.get_mut(&id).unwrap().gamemode = 3;
    step(&mut s, 10);
    assert_eq!(delay(&s), 3);
    s.players.get_mut(&id).unwrap().gamemode = 0;
    s.rules.set("spawner_blocks_work", 0);
    step(&mut s, 10);
    assert_eq!(delay(&s), 3, "switched off by the game rule");
    s.rules.set("spawner_blocks_work", 1);
    step(&mut s, 2);
    assert_eq!(delay(&s), 1);
}

#[test]
fn light_rules_replace_the_mob_rules() {
    // Zombies do not spawn in daylight by their own rules...
    let (mut s, _id, _rx) = with_spawner("spawner-light", "{Delay:0s,SpawnData:{entity:{id:\"minecraft:zombie\"}},SpawnPotentials:[]}");
    step(&mut s, 60);
    assert!(of_type(&s, ty::ZOMBIE).is_empty(), "too bright for zombies");
    assert_eq!(delay(&s), 0, "it keeps trying every tick");
    // ...but custom spawn rules only look at the light limits they give.
    s.world.set_block_entity(P[0], P[1], P[2], "mob_spawner", nbt(&format!("{{Delay:0s,SpawnData:{{entity:{{id:\"minecraft:zombie\"}},{ANY_LIGHT}}},SpawnPotentials:[]}}")));
    step(&mut s, 30);
    assert!(!of_type(&s, ty::ZOMBIE).is_empty(), "the rewritten block entity is picked up and zombies come");
    // Limits the place does not meet (no sky light at noon in the open) stop it again.
    let n = of_type(&s, ty::ZOMBIE).len();
    let dark = "{Delay:0s,SpawnData:{entity:{id:\"minecraft:zombie\"},custom_spawn_rules:{sky_light_limit:[0,3]}},SpawnPotentials:[]}";
    s.world.set_block_entity(P[0], P[1], P[2], "mob_spawner", nbt(dark));
    step(&mut s, 60);
    assert_eq!(of_type(&s, ty::ZOMBIE).len(), n);
    // Peaceful keeps monsters out even with custom rules.
    s.world.set_block_entity(P[0], P[1], P[2], "mob_spawner", nbt(&format!("{{Delay:0s,SpawnData:{{entity:{{id:\"minecraft:zombie\"}},{ANY_LIGHT}}},SpawnPotentials:[]}}")));
    s.s.difficulty = 0;
    step(&mut s, 60);
    assert_eq!(of_type(&s, ty::ZOMBIE).len(), n);
}

#[test]
fn six_of_a_kind_nearby_is_enough() {
    let (mut s, _id, _rx) = with_spawner("spawner-crowd", &format!("{{Delay:0s,SpawnData:{{entity:{{id:\"minecraft:zombie\"}},{ANY_LIGHT}}},SpawnPotentials:[]}}"));
    for i in 0..6 {
        s.spawn_mob(ty::ZOMBIE, [2.5, -60.0, -3.5 + i as f64], crate::game::mob::SpawnReason::Command, None);
    }
    step(&mut s, 3);
    assert_eq!(of_type(&s, ty::ZOMBIE).len(), 6, "no more while six are within the spawn range");
    // 200 to 799 when it gave up, counted down in the two ticks since.
    assert!((198..800).contains(&delay(&s)), "and it waits a full delay before looking again");
    // Other kinds do not count.
    let (mut s, _id, _rx) = with_spawner("spawner-crowd-2", &format!("{{Delay:0s,SpawnData:{{entity:{{id:\"minecraft:zombie\"}},{ANY_LIGHT}}},SpawnPotentials:[]}}"));
    for i in 0..6 {
        s.spawn_mob(ty::HUSK, [2.5, -60.0, -3.5 + i as f64], crate::game::mob::SpawnReason::Command, None);
    }
    step(&mut s, 40);
    assert!(!of_type(&s, ty::ZOMBIE).is_empty());
}

#[test]
fn potentials_are_drawn_by_weight_and_shown_to_clients() {
    let data = format!(
        "{{Delay:-1s,MinSpawnDelay:10s,MaxSpawnDelay:10s,SpawnPotentials:[{{data:{{entity:{{id:\"minecraft:cow\"}},{ANY_LIGHT}}},weight:1}},{{data:{{entity:{{id:\"minecraft:sheep\"}},{ANY_LIGHT}}},weight:0}}]}}"
    );
    let (mut s, _id, mut rx) = with_spawner("spawner-potentials", &data);
    drain(&mut rx);
    // A delay of -1 starts a fresh countdown and draws what comes next.
    step(&mut s, 1);
    assert_eq!(delay(&s), 9, "min and max the same: exactly that, less this tick");
    let be = saved(&s);
    assert_eq!(be.compound("SpawnData").and_then(|d| d.compound("entity")).and_then(|e| e.str("id")), Some("minecraft:cow"), "the weightless sheep is never drawn");
    assert_eq!(be.list("SpawnPotentials").map(|l| l.len()), Some(2));
    let shown: Vec<Compound> = drain(&mut rx)
        .iter()
        .filter_map(|e| match &**e {
            Event::BlockEntityData { x: 0, y: -60, z: 0, ty: "mob_spawner", data, .. } => Some((**data).clone()),
            _ => None,
        })
        .collect();
    assert_eq!(shown.len(), 1, "clients get the new mob to show");
    let tag = crate::world::encode::java_update_tag("mob_spawner", &shown[0]);
    assert!(tag.get("SpawnData").is_some() && tag.get("SpawnPotentials").is_none(), "without the list, as vanilla's update tag");
    let bedrock = crate::world::encode::bedrock_block_actor(0, -60, 0, s.bs(P), Some(&shown[0])).unwrap();
    assert_eq!((bedrock.str("id"), bedrock.str("EntityIdentifier")), (Some("MobSpawner"), Some("minecraft:cow")));
    step(&mut s, 40);
    assert!(!of_type(&s, ty::COW).is_empty() && of_type(&s, ty::SHEEP).is_empty());
}

#[test]
fn an_empty_spawner_only_counts() {
    let (mut s, _id, mut rx) = with_spawner("spawner-empty", "");
    step(&mut s, 20);
    assert_eq!(delay(&s), 0);
    step(&mut s, 2);
    assert!((199..800).contains(&delay(&s)), "nothing to make: a new delay");
    assert!(s.mobs.list.is_empty());
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::BlockAction { action: 1, .. })));
    // What it holds is what vanilla saves for a spawner that was never set up.
    s.store_spawners();
    let be = saved(&s);
    assert_eq!(be.str("id"), Some("minecraft:mob_spawner"));
    assert!(matches!(be.get("Delay"), Some(Tag::Short(d)) if (198..800).contains(d)));
    assert_eq!((be.get("MinSpawnDelay"), be.get("MaxSpawnDelay"), be.get("SpawnCount")), (Some(&Tag::Short(200)), Some(&Tag::Short(800)), Some(&Tag::Short(4))));
    assert_eq!((be.get("MaxNearbyEntities"), be.get("RequiredPlayerRange"), be.get("SpawnRange")), (Some(&Tag::Short(6)), Some(&Tag::Short(16)), Some(&Tag::Short(4))));
    assert!(be.compound("SpawnData").is_some_and(|d| d.compound("entity").is_some_and(|e| e.0.is_empty())));
}

#[test]
fn a_spawn_egg_sets_the_mob() {
    let (mut s, id, mut rx) = with_spawner("spawner-egg", "");
    step(&mut s, 1);
    drain(&mut rx);
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, stack("skeleton_spawn_egg", 3));
    let state = s.bs(P);
    s.use_spawn_egg(id, slot, P, state, 1);
    assert!(s.mobs.list.is_empty(), "the egg goes into the spawner, not onto the ground");
    assert_eq!(s.players[&id].inv.slots[slot].count, 2, "and is used up");
    let be = saved(&s);
    assert_eq!(be.compound("SpawnData").and_then(|d| d.compound("entity")).and_then(|e| e.str("id")), Some("minecraft:skeleton"));
    assert_eq!(be.list("SpawnPotentials").map(|l| l.len()), Some(0), "the list of a spawner just placed stays empty");
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::BlockEntityData { ty: "mob_spawner", .. })));
    // Creative players keep the egg; with the game rule off nothing happens.
    s.players.get_mut(&id).unwrap().gamemode = 1;
    s.players.get_mut(&id).unwrap().inv.set(slot, stack("creeper_spawn_egg", 1));
    s.use_spawn_egg(id, slot, P, state, 1);
    assert_eq!(s.players[&id].inv.slots[slot].count, 1);
    assert_eq!(saved(&s).compound("SpawnData").and_then(|d| d.compound("entity")).and_then(|e| e.str("id")), Some("minecraft:creeper"));
    s.rules.set("spawner_blocks_work", 0);
    s.players.get_mut(&id).unwrap().inv.set(slot, stack("pig_spawn_egg", 1));
    s.use_spawn_egg(id, slot, P, state, 1);
    assert_eq!(saved(&s).compound("SpawnData").and_then(|d| d.compound("entity")).and_then(|e| e.str("id")), Some("minecraft:creeper"));
    assert!(s.mobs.list.is_empty());
}

#[test]
fn the_countdown_is_saved_and_a_replaced_spawner_forgotten() {
    let (mut s, _id, _rx) = with_spawner("spawner-save", "{Delay:100s,SpawnData:{entity:{id:\"minecraft:pig\"}},SpawnPotentials:[]}");
    step(&mut s, 30);
    assert_eq!(saved(&s).get("Delay"), Some(&Tag::Short(100)), "the chunk is not rewritten every tick");
    s.store_spawners();
    assert_eq!(saved(&s).get("Delay"), Some(&Tag::Short(70)));
    // Out of everyone's range it is written back and let go.
    step(&mut s, 5);
    s.spawner_left(P);
    assert_eq!(saved(&s).get("Delay"), Some(&Tag::Short(65)));
    assert!(s.eng.spawners.is_empty());
    // Another block in its place, then a new spawner: nothing of the old one is left.
    step(&mut s, 1);
    assert!(!s.eng.spawners.is_empty());
    s.command_setblock(P, "stone");
    assert!(s.eng.spawners.is_empty());
    s.command_setblock(P, "spawner");
    step(&mut s, 1);
    assert_eq!(delay(&s), 19, "a new spawner starts at one second");
}

#[test]
fn spawn_data_with_passengers_and_a_fixed_place() {
    let data = "{Delay:0s,SpawnData:{entity:{id:\"minecraft:spider\",Pos:[3.5d,-60.0d,2.5d],Passengers:[{id:\"minecraft:skeleton\"}]},custom_spawn_rules:{}},SpawnPotentials:[]}";
    let (mut s, _id, _rx) = with_spawner("spawner-jockey", data);
    step(&mut s, 1);
    let spiders = of_type(&s, ty::SPIDER);
    assert_eq!(spiders.len(), 1, "the place is fixed, so the first is in the way of the rest");
    assert_eq!(s.mobs.list[&spiders[0]].pos, [3.5, -60.0, 2.5]);
    let riders = of_type(&s, ty::SKELETON);
    assert_eq!(riders.len(), 1);
    assert_eq!(s.mobs.list[&riders[0]].vehicle, Some(spiders[0]), "with its rider on its back");
}
