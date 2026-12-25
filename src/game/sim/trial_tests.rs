//! Trial spawners, ominous item spawners and vaults on the flat test world (grass top at
//! y = -61, players stand at y = -60).

use super::environment_tests::join;
use super::redstone_tests::{sim, stack, TestSim};
use super::update::*;
use super::*;
use crate::game::effect;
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

/// One game tick of what these blocks need: the clock, scheduled ticks, the block
/// entities, and the entities the sim flies (ominous item spawners).
fn step(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_level();
        s.refresh_tickers();
        s.tick_machines();
        s.tick_projectiles();
        s.flush();
    }
}

/// Zombies, two in all and one at a time, a second apart; ten seconds of cooldown.
const ZOMBIES: &str = "{normal_config:{spawn_potentials:[{data:{entity:{id:\"minecraft:zombie\"}},weight:1}],total_mobs:2f,simultaneous_mobs:1f,total_mobs_added_per_player:0f,simultaneous_mobs_added_per_player:0f,ticks_between_spawn:20,spawn_range:3},target_cooldown_length:200}";

/// A test world with a survival player five blocks from a trial spawner holding `data`.
fn with_trial(name: &str, data: &str) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    s.s.difficulty = 2;
    let (id, rx) = join(&mut s, [5.5, -60.0, 0.5]);
    s.command_setblock(P, "trial_spawner");
    if !data.is_empty() {
        s.world.set_block_entity(P[0], P[1], P[2], "trial_spawner", nbt(data));
    }
    (s, id, rx)
}

fn state(s: &Sim) -> &'static str {
    kind::value(s.bs(P), "trial_spawner_state").unwrap()
}

fn ominous(s: &Sim) -> bool {
    kind::get_bool(s.bs(P), "ominous")
}

fn of_type(s: &Sim, t: u16) -> Vec<i32> {
    s.mobs.list.values().filter(|m| m.ty == t && !m.removed).map(|m| m.id).collect()
}

fn items(s: &Sim) -> Vec<ItemStack> {
    let mut ids: Vec<i32> = s.entities.keys().copied().collect();
    ids.sort_unstable();
    ids.iter()
        .filter_map(|id| match &s.entities[id].body {
            Body::Item { stack, .. } => Some(stack.clone()),
            _ => None,
        })
        .collect()
}

fn saved(s: &Sim) -> Compound {
    s.world.block_entity(P[0], P[1], P[2]).expect("block entity")
}

fn working(s: &Sim) -> &crate::game::trial::TrialSpawner {
    &s.eng.spawners.trial.get(&P).expect("a working trial spawner").now
}

fn level_events(events: &[Arc<Event>], id: i32) -> Vec<([i32; 3], i32)> {
    events
        .iter()
        .filter_map(|e| match &**e {
            Event::LevelEvent { x, y, z, java, data, .. } if *java == id => Some(([*x, *y, *z], *data)),
            _ => None,
        })
        .collect()
}

/// The effects a Bedrock client is told to show, from the corner of the block at P.
fn shown_on_bedrock(events: &[Arc<Event>]) -> Vec<(i32, i32, [f32; 3])> {
    events
        .iter()
        .filter_map(|e| match &**e {
            Event::BedrockLevelEvent { pos, id, data } => Some((*id, *data, [0, 1, 2].map(|i| pos[i] - P[i] as f32))),
            _ => None,
        })
        .collect()
}

fn heard(events: &[Arc<Event>], name: &str) -> usize {
    events.iter().filter(|e| matches!(&***e, Event::Sound { java, .. } if *java == name)).count()
}

/// Step until `done`, at most `max` ticks. The ticks it took.
fn until(s: &mut Sim, max: u32, done: impl Fn(&Sim) -> bool) -> u32 {
    let mut n = 0;
    while !done(s) && n < max {
        step(s, 1);
        n += 1;
    }
    assert!(done(s), "still waiting after {max} ticks");
    n
}

#[test]
fn a_trial_runs_from_first_player_to_cooldown() {
    let (mut s, id, mut rx) = with_trial("trial-run", ZOMBIES);
    step(&mut s, 1);
    assert_eq!(state(&s), "waiting_for_players", "it has a mob to show");
    assert!(of_type(&s, ty::ZOMBIE).is_empty());
    // Players are looked for once a second.
    let n = until(&mut s, 21, |s| state(s) == "active");
    assert!(n <= 20);
    let uuid = s.players[&id].snap.uuid;
    assert_eq!(working(&s).players, vec![uuid]);
    let events = drain(&mut rx);
    assert_eq!(level_events(&events, 3013), vec![(P, 1)], "one player found");
    let shown: Vec<&Compound> = events
        .iter()
        .filter_map(|e| match &**e {
            Event::BlockEntityData { ty: "trial_spawner", data, .. } => Some(&**data),
            _ => None,
        })
        .collect();
    assert!(!shown.is_empty(), "the block entity goes with each new state");
    let tag = crate::world::encode::java_update_tag("trial_spawner", shown.last().unwrap());
    assert_eq!(tag.compound("spawn_data").and_then(|d| d.compound("entity")).and_then(|e| e.str("id")), Some("minecraft:zombie"));
    assert!(matches!(tag.get("next_mob_spawns_at"), Some(Tag::Long(_))), "an active spawner tells when the next mob comes");
    assert_eq!(tag.0.len(), 2, "and nothing of what the server keeps: {tag:?}");
    let bedrock = crate::world::encode::bedrock_block_actor(0, -60, 0, s.bs(P), Some(shown.last().unwrap())).unwrap();
    assert_eq!(bedrock.compound("spawn_data").and_then(|d| d.str("TypeId")), Some("minecraft:zombie"));
    // No mob for two seconds after a new player, then one at a time.
    let found_at = s.world.game_time();
    until(&mut s, 400, |s| !of_type(s, ty::ZOMBIE).is_empty());
    assert!(s.world.game_time() - found_at >= 39, "the first comes two seconds after the player: {}", s.world.game_time() - found_at);
    let first = of_type(&s, ty::ZOMBIE)[0];
    {
        let m = &s.mobs.list[&first];
        assert!(m.persistent && m.spawn_reason == crate::game::mob::SpawnReason::TrialSpawner);
        assert!((m.pos[0] - 0.5).abs() <= 3.0 && (m.pos[2] - 0.5).abs() <= 3.0, "within the spawn range: {:?}", m.pos);
        let events = drain(&mut rx);
        assert_eq!(level_events(&events, 3011), vec![(P, 0)], "flames at the spawner");
        assert_eq!(level_events(&events, 3012), vec![(m.block_pos(), 0)], "and where the mob appears");
        let feet = [0, 1, 2].map(|i| (m.pos[i] - P[i] as f64) as f32);
        let mut flames = shown_on_bedrock(&events);
        flames.retain(|e| e.0 == 3612);
        assert_eq!(flames, vec![(3612, 0, [0.0; 3]), (3612, 0, feet)], "Bedrock: at the block's corner and at the mob's feet");
    }
    assert_eq!(working(&s).mobs, vec![s.mobs.list[&first].uuid]);
    step(&mut s, 100);
    assert_eq!(of_type(&s, ty::ZOMBIE).len(), 1, "one at a time");
    assert_eq!(state(&s), "active");
    // The second comes a second after the first dies; after it the trial is won.
    s.mobs.list.get_mut(&first).unwrap().removed = true;
    let died_at = s.world.game_time();
    until(&mut s, 400, |s| !of_type(s, ty::ZOMBIE).is_empty());
    assert!(s.world.game_time() - died_at >= 20);
    let second = of_type(&s, ty::ZOMBIE)[0];
    step(&mut s, 60);
    assert_eq!(of_type(&s, ty::ZOMBIE).len(), 1, "two in all");
    s.mobs.list.get_mut(&second).unwrap().removed = true;
    drain(&mut rx);
    until(&mut s, 5, |s| state(s) == "waiting_for_reward_ejection");
    let won_at = s.world.game_time();
    assert_eq!(working(&s).cooldown_ends_at, won_at as i64 + 200);
    until(&mut s, 45, |s| state(s) == "ejecting_reward");
    assert_eq!(s.world.game_time() - won_at, 40, "the shutter opens two seconds later");
    assert_eq!(heard(&drain(&mut rx), "block.trial_spawner.open_shutter"), 1);
    assert!(items(&s).is_empty());
    // A reward for each player, a second and a half apart, then it closes.
    until(&mut s, 35, |s| !items(s).is_empty());
    assert_eq!(s.world.game_time() - won_at, 60);
    assert!(working(&s).players.is_empty(), "the player has had the reward");
    assert!(working(&s).ejecting.is_some());
    let events = drain(&mut rx);
    assert_eq!(level_events(&events, 3014), vec![(P, 0)]);
    assert_eq!(shown_on_bedrock(&events), vec![(3613, 0, [0.0; 3])]);
    until(&mut s, 35, |s| state(s) == "cooldown");
    assert_eq!(s.world.game_time() - won_at, 90);
    assert_eq!(heard(&drain(&mut rx), "block.trial_spawner.close_shutter"), 1);
    // The player standing there does not start it again until the cooldown is over.
    step(&mut s, 60);
    assert_eq!(state(&s), "cooldown");
    until(&mut s, 60, |s| state(s) != "cooldown");
    assert_eq!(s.world.game_time() - won_at, 200);
    assert_eq!(state(&s), "waiting_for_players");
    until(&mut s, 21, |s| state(s) == "active");
}

#[test]
fn creative_players_and_players_out_of_sight_start_nothing() {
    let (mut s, id, _rx) = with_trial("trial-sight", ZOMBIES);
    s.players.get_mut(&id).unwrap().gamemode = 1;
    step(&mut s, 45);
    assert_eq!(state(&s), "waiting_for_players", "creative players are not counted");
    s.players.get_mut(&id).unwrap().gamemode = 0;
    // A stone wall between them hides the spawner; a glass one does not.
    for y in -60..=-56 {
        for z in -3..=3 {
            s.command_setblock([3, y, z], "stone");
        }
    }
    step(&mut s, 45);
    assert_eq!(state(&s), "waiting_for_players", "the spawner must be in sight");
    for y in -60..=-56 {
        for z in -3..=3 {
            s.command_setblock([3, y, z], "glass");
        }
    }
    until(&mut s, 21, |s| state(s) == "active");
    // Fifteen blocks away is out of range for a second player; the game rule stops it all.
    s.rules.set("spawner_blocks_work", 0);
    step(&mut s, 2);
    assert_eq!(state(&s), "waiting_for_players");
    assert!(working(&s).players.is_empty(), "and the trial is forgotten");
}

#[test]
fn bad_omen_makes_the_trial_ominous() {
    let (mut s, id, mut rx) = with_trial("trial-ominous", ZOMBIES);
    until(&mut s, 25, |s| state(s) == "active");
    until(&mut s, 400, |s| !of_type(s, ty::ZOMBIE).is_empty());
    let zombie = of_type(&s, ty::ZOMBIE)[0];
    let at = s.mobs.list[&zombie].block_pos();
    drain(&mut rx);
    assert!(s.add_effect(id, effect::Effect::new(effect::BAD_OMEN, 6000, 1)));
    until(&mut s, 21, ominous);
    let now = s.world.game_time() as i64;
    let pl = &s.players[&id];
    assert!(pl.effect(effect::BAD_OMEN).is_none(), "Bad Omen is used up");
    let omen = pl.effect(effect::TRIAL_OMEN).expect("Trial Omen");
    assert_eq!((omen.duration, omen.amplifier), (36000, 0), "fifteen minutes for each level of Bad Omen");
    let events = drain(&mut rx);
    let eye = [5, -59, 0];
    assert_eq!(level_events(&events, 3020), vec![(eye, 0), (P, 1)], "at the player and at the spawner");
    let mut omens = shown_on_bedrock(&events);
    omens.retain(|e| e.0 != 3612);
    assert_eq!(omens, vec![(3616, 0, [0.0; 3]), (3615, 1, [0.0; 3])], "Bedrock: at the spawner alone");
    assert!(s.mobs.list[&zombie].removed, "the mobs of the ordinary trial go");
    assert!(level_events(&events, 3012).contains(&(at, 0)));
    let t = working(&s);
    assert!(t.mobs.is_empty() && t.total_mobs_spawned == 0);
    assert_eq!(t.cooldown_ends_at, now + 160, "the first item comes eight seconds later");
    assert_eq!(state(&s), "active");
    assert!(level_events(&events, 3019).is_empty() && level_events(&events, 3013).is_empty(), "no detection effect on top of turning ominous");
    // Eight seconds on an ominous item spawner hangs above the player or a mob.
    until(&mut s, 400, |s| !of_type(s, ty::OMINOUS_ITEM_SPAWNER).is_empty());
    assert!(s.world.game_time() as i64 - now >= 160);
    let spawner = of_type(&s, ty::OMINOUS_ITEM_SPAWNER)[0];
    let (pos, after) = {
        let m = &s.mobs.list[&spawner];
        assert!(!crate::game::mob::ominous::item(m).is_empty());
        // (One zombie in twenty is a baby, half as tall.)
        assert!(m.pos[1] >= -58.5, "above heads: {:?}", m.pos);
        (m.pos, crate::game::mob::ominous::after(m))
    };
    assert!((60..=120).contains(&after));
    assert_eq!(heard(&drain(&mut rx), "block.trial_spawner.spawn_item_begin"), 1);
    assert_eq!(working(&s).cooldown_ends_at, s.world.game_time() as i64 + 160, "and the next eight seconds after it");
    // It warns, lets its item go and is gone.
    let before = (s.mobs.list.len(), s.entities.len());
    until(&mut s, 125, |s| s.mobs.list[&spawner].removed);
    let events = drain(&mut rx);
    assert_eq!(heard(&events, "block.trial_spawner.about_to_spawn_item"), 1);
    assert_eq!(level_events(&events, 3021), vec![(pos.map(|v| v.floor() as i32), 1)]);
    assert!(shown_on_bedrock(&events).iter().all(|e| e.0 != 3613), "Bedrock only hears it");
    assert!((s.mobs.list.len(), s.entities.len()) != before, "a projectile or an item came out");
    // The block entity saves what vanilla saves.
    s.store_spawners();
    let be = saved(&s);
    assert!(matches!(be.get("registered_players"), Some(Tag::List(11, l)) if l.len() == 1));
    assert!(be.compound("normal_config").is_some() && be.get("ominous_config").is_none(), "only what differs from the defaults");
}

#[test]
fn an_ominous_spawner_calms_down_after_its_cooldown() {
    let (mut s, _id, _rx) = with_trial("trial-calm", "{target_cooldown_length:100,cooldown_ends_at:50L}");
    s.command_setblock(P, "trial_spawner[ominous=true,trial_spawner_state=cooldown]");
    s.world.set_block_entity(P[0], P[1], P[2], "trial_spawner", nbt("{target_cooldown_length:100,cooldown_ends_at:50L}"));
    step(&mut s, 30);
    assert_eq!((state(&s), ominous(&s)), ("cooldown", true), "nobody is looked for while an ominous spawner cools down");
    until(&mut s, 25, |s| state(s) != "cooldown");
    assert_eq!(s.world.game_time(), 50);
    assert_eq!((state(&s), ominous(&s)), ("waiting_for_players", false));
    assert_eq!(working(&s).cooldown_ends_at, 0);
}

#[test]
fn a_spawn_egg_sets_what_both_trials_make() {
    let (mut s, id, mut rx) = with_trial("trial-egg", ZOMBIES);
    until(&mut s, 25, |s| state(s) == "active");
    drain(&mut rx);
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, stack("pig_spawn_egg", 2));
    let block = s.bs(P);
    s.use_spawn_egg(id, slot, P, block, 1);
    assert_eq!(s.players[&id].inv.slots[slot].count, 1);
    assert_eq!(state(&s), "inactive", "it starts over");
    assert!(of_type(&s, ty::PIG).is_empty());
    let be = saved(&s);
    for cfg in ["normal_config", "ominous_config"] {
        let list = be.compound(cfg).and_then(|c| c.list("spawn_potentials")).unwrap_or_else(|| panic!("{cfg}: {be:?}"));
        let ids: Vec<Option<&str>> =
            list.iter().map(|t| t.as_compound().and_then(|c| c.compound("data")).and_then(|d| d.compound("entity")).and_then(|e| e.str("id"))).collect();
        assert_eq!(ids, vec![Some("minecraft:pig")], "{cfg}");
    }
    assert_eq!(be.compound("normal_config").and_then(|c| c.int("ticks_between_spawn")), Some(20), "the rest of the trial stays");
    assert!(be.get("registered_players").is_none() && be.get("spawn_data").is_none());
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::BlockEntityData { ty: "trial_spawner", .. })));
    until(&mut s, 45, |s| state(s) == "active");
    until(&mut s, 400, |s| !of_type(s, ty::PIG).is_empty());
}

#[test]
fn rewritten_data_restarts_the_working_copy_and_leaving_saves_it() {
    let (mut s, _id, _rx) = with_trial("trial-data", ZOMBIES);
    until(&mut s, 25, |s| state(s) == "active");
    assert_eq!(working(&s).players.len(), 1);
    // `/data merge` and the like write the block entity: the trial goes on from that.
    s.world.set_block_entity(P[0], P[1], P[2], "trial_spawner", nbt("{required_player_range:2}"));
    step(&mut s, 1);
    assert_eq!(working(&s).config.required_player_range, 2);
    assert!(working(&s).players.is_empty());
    // Nothing to make now: inactive.
    assert_eq!(state(&s), "inactive");
    // A spawner whose chunk stops ticking is written back and let go.
    s.world.set_block_entity(P[0], P[1], P[2], "trial_spawner", nbt(ZOMBIES));
    until(&mut s, 60, |s| state(s) == "active");
    assert!(saved(&s).get("registered_players").is_some(), "written with the state change");
    until(&mut s, 400, |s| !of_type(s, ty::ZOMBIE).is_empty());
    s.spawner_left(P);
    assert!(s.eng.spawners.is_empty());
    let be = saved(&s);
    assert!(matches!(be.get("current_mobs"), Some(Tag::List(11, l)) if l.len() == 1));
    assert_eq!(be.get("total_mobs_spawned"), Some(&Tag::Int(1)));
    // Back again it knows its mob by its UUID.
    step(&mut s, 5);
    assert_eq!(working(&s).mobs.len(), 1);
    assert_eq!(s.eng.spawners.trial[&P].mob_ids(), &of_type(&s, ty::ZOMBIE)[..]);
    s.command_setblock(P, "stone");
    assert!(s.eng.spawners.is_empty());
}

// ---------- vaults ----------

fn vault_state(s: &Sim) -> &'static str {
    kind::value(s.bs(P), "vault_state").unwrap()
}

fn vault(s: &Sim) -> &crate::game::trial::Vault {
    &s.eng.spawners.vault.get(&P).expect("a working vault").now
}

fn with_vault(name: &str, data: &str) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    let (id, rx) = join(&mut s, [2.5, -60.0, 0.5]);
    s.command_setblock(P, "vault");
    if !data.is_empty() {
        s.world.set_block_entity(P[0], P[1], P[2], "vault", nbt(data));
    }
    (s, id, rx)
}

#[test]
fn a_vault_wakes_for_a_player_and_pays_out_for_a_key() {
    let (mut s, id, mut rx) = with_vault("vault-key", "");
    let uuid = s.players[&id].snap.uuid;
    step(&mut s, 1);
    assert_eq!(vault_state(&s), "active");
    assert_eq!(vault(&s).connected, vec![uuid]);
    assert!(!vault(&s).display_item.is_empty(), "it shows one of its prizes");
    let events = drain(&mut rx);
    assert_eq!(level_events(&events, 3015), vec![(P, 0)]);
    let shown: Vec<&Compound> = events
        .iter()
        .filter_map(|e| match &**e {
            Event::BlockEntityData { ty: "vault", data, .. } => Some(&**data),
            _ => None,
        })
        .collect();
    assert_eq!(shown.len(), 1);
    let tag = crate::world::encode::java_update_tag("vault", shown[0]);
    assert_eq!(tag.0.len(), 1, "clients get the shared data only: {tag:?}");
    let shared = tag.compound("shared_data").unwrap();
    assert!(shared.compound("display_item").is_some());
    assert!(matches!(shared.get("connected_players"), Some(Tag::List(11, l)) if l.len() == 1));
    let bedrock = crate::world::encode::bedrock_block_actor(0, -60, 0, s.bs(P), Some(shown[0])).unwrap();
    assert!(matches!(bedrock.get("connected_players"), Some(Tag::List(4, l)) if l == &vec![Tag::Long(id as i64)]), "{bedrock:?}");
    assert!(matches!(bedrock.get("connected_particle_range"), Some(Tag::Float(r)) if *r == 4.5));
    assert!(bedrock.compound("display_item").is_some_and(|i| i.str("Name").is_some()), "{bedrock:?}");
    // The wrong item only rattles, at most every 15 ticks.
    step(&mut s, 20);
    drain(&mut rx);
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, stack("stick", 1));
    let block = s.bs(P);
    assert!(s.vault_use(id, slot, P, block));
    assert!(s.vault_use(id, slot, P, block));
    assert_eq!(heard(&drain(&mut rx), "block.vault.insert_item_fail"), 1);
    assert_eq!(s.players[&id].inv.slots[slot].count, 1);
    // An empty hand is not the vault's business.
    s.players.get_mut(&id).unwrap().inv.set(slot, ItemStack::EMPTY);
    assert!(!s.vault_use(id, slot, P, block));
    // A trial key unlocks it.
    s.players.get_mut(&id).unwrap().inv.set(slot, stack("trial_key", 2));
    assert!(s.vault_use(id, slot, P, block));
    assert_eq!(s.players[&id].inv.slots[slot].count, 1, "one key is used");
    assert_eq!(vault_state(&s), "unlocking");
    let prizes = vault(&s).items_to_eject.len();
    assert!(prizes > 0);
    assert_eq!(vault(&s).rewarded, vec![uuid]);
    assert!(vault(&s).connected.is_empty(), "a player who has had the reward is let go");
    let unlocked_at = s.world.game_time();
    let events = drain(&mut rx);
    assert_eq!(heard(&events, "block.vault.insert_item"), 1);
    assert!(events.iter().any(|e| matches!(&**e, Event::BlockEntityData { ty: "vault", .. })));
    until(&mut s, 20, |s| vault_state(s) == "ejecting");
    assert_eq!(s.world.game_time() - unlocked_at, 14);
    assert_eq!(heard(&drain(&mut rx), "block.vault.open_shutter"), 1);
    // The prizes come out one a second, the first a second after the shutter opens.
    until(&mut s, 25, |s| !items(s).is_empty());
    assert_eq!(s.world.game_time() - unlocked_at, 34);
    until(&mut s, 20 * prizes as u32 + 25, |s| vault_state(s) == "inactive");
    assert_eq!(items(&s).len(), prizes);
    assert_eq!(s.world.game_time() - unlocked_at, 34 + 20 * prizes as u64);
    let events = drain(&mut rx);
    assert_eq!(level_events(&events, 3017).len(), prizes);
    assert_eq!(heard(&events, "block.vault.eject_item"), prizes);
    let far: Vec<i32> = events
        .iter()
        .filter_map(|e| match &**e {
            Event::LevelSound { name: "vault.eject_item", extra, .. } => Some(*extra),
            _ => None,
        })
        .collect();
    assert_eq!(far.len(), prizes);
    assert!(far.is_sorted() && far.last() == Some(&1000), "Bedrock hears how far it is in thousandths: {far:?}");
    assert_eq!(heard(&events, "block.vault.close_shutter"), 1);
    assert_eq!(level_events(&events, 3016), vec![(P, 0)]);
    assert!(vault(&s).display_item.is_empty());
    // It stays shut for that player.
    step(&mut s, 45);
    assert_eq!(vault_state(&s), "inactive");
    let block = s.bs(P);
    assert!(!s.vault_use(id, slot, P, block), "an inactive vault takes no key");
    // What is saved is what vanilla saves.
    s.store_spawners();
    let be = saved(&s);
    let server = be.compound("server_data").unwrap();
    assert!(matches!(server.get("rewarded_players"), Some(Tag::List(11, l)) if l.len() == 1));
    assert!(matches!(server.get("state_updating_resumes_at"), Some(Tag::Long(_))));
    assert!(be.compound("shared_data").is_some_and(|s| s.0.is_empty()), "nothing shown, nobody connected");
    assert_eq!(be.compound("config").and_then(|c| c.compound("key_item")).and_then(|k| k.str("id")), Some("minecraft:trial_key"));
}

#[test]
fn a_rewarded_player_is_turned_away_while_another_keeps_it_awake() {
    let (mut s, id, mut rx) = with_vault("vault-two", "");
    let (other, _rx2) = join(&mut s, [-1.5, -60.0, 0.5]);
    let uuid = s.players[&id].snap.uuid;
    s.world.set_block_entity(
        P[0],
        P[1],
        P[2],
        "vault",
        nbt(&format!("{{server_data:{{rewarded_players:[{}]}}}}", crate::command::snbt::to_snbt(&crate::game::mob::save::uuid_tag(uuid)))),
    );
    step(&mut s, 1);
    assert_eq!(vault_state(&s), "active");
    assert_eq!(vault(&s).connected, vec![s.players[&other].snap.uuid], "only the player still owed a reward");
    step(&mut s, 20);
    drain(&mut rx);
    let slot = s.players[&id].inv.selected;
    s.players.get_mut(&id).unwrap().inv.set(slot, stack("trial_key", 1));
    let block = s.bs(P);
    assert!(s.vault_use(id, slot, P, block));
    assert_eq!(heard(&drain(&mut rx), "block.vault.reject_rewarded_player"), 1);
    assert_eq!(s.players[&id].inv.slots[slot].count, 1, "the key is kept");
    assert_eq!(vault_state(&s), "active");
    // Spectators do not wake it; out of range it goes back to sleep.
    s.players.get_mut(&other).unwrap().gamemode = 3;
    until(&mut s, 25, |s| vault_state(s) == "inactive");
    s.players.get_mut(&other).unwrap().gamemode = 1;
    until(&mut s, 25, |s| vault_state(s) == "active");
    s.players.get_mut(&other).unwrap().snap.pos.x = -4.5;
    until(&mut s, 25, |s| vault_state(s) == "inactive");
}
