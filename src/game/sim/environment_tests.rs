//! Tests for what the world does to players (environment.rs).

use super::redstone_tests::{TestSim, sim, st};
use crate::data::generated as ids;
use super::*;
use crate::game::player::Player;

/// A survival player standing at `at` (feet), with the receiver for its events.
pub(super) fn join(s: &mut Sim, at: [f64; 3]) -> (i32, tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) {
    let id = 1000 + s.players.total() as i32;
    let snap = PlayerSnapshot {
        id,
        uuid: uuid::Uuid::from_u128(id as u128),
        name: format!("p{id}").into(),
        edition: Edition::Java,
        pos: Pos { x: at[0], y: at[1], z: at[2], yaw: 0.0, pitch: 0.0, on_ground: true },
        gamemode: 0,
        properties: Arc::new([]),
        bedrock: None,
        skin: None,
        equipment: Arc::new(Default::default()),
        look: Default::default(),
        attrs: Default::default(),
        dim: Default::default(),
        shoulders: [None; 2], on_body: None,
        list_name: None,
        list_order: 0,
        shown_name: None,
        op: false,
        chat_key: None,
    };
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut p = Player::new(snap, tx.into(), 0);
    p.dress();
    p.spawn_protection = 0;
    s.players.insert(id, p);
    // Full hunger would heal the damage back.
    s.s.natural_regeneration = false;
    (id, rx)
}

fn tick(s: &mut Sim, id: i32, n: u32) {
    for _ in 0..n {
        s.whole_player_tick(id);
        s.flush();
    }
}

fn health(s: &Sim, id: i32) -> f32 {
    s.players[&id].health
}

fn floor(t: &mut TestSim, y: i32) {
    for x in -3..=3 {
        for z in -3..=3 {
            t.set_block_flags([x, y, z], st("stone", &[]), 2);
        }
    }
}

#[test]
fn lava_burns_and_sets_players_alight() {
    let mut t = sim("env-lava");
    floor(&mut t, 0);
    t.set_block_flags([0, 1, 0], st("lava", &[("level", "0")]), 2);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    tick(&mut t, id, 1);
    assert_eq!(health(&t, id), 16.0, "lava does 4 damage");
    assert!(t.players[&id].env.fire >= 299, "lava sets the player alight for 15 s");
    t.tell_of_players();
    assert!(!t.players[&id].snap.look.on_fire, "others see the player burn from its next turn on");
    // Out of the lava, the player keeps burning: a point of damage a second.
    t.set_block_flags([0, 1, 0], ids::AIR, 2);
    let before = health(&t, id);
    // (The second right after the lava hit falls in the hurt cooldown.)
    tick(&mut t, id, 60);
    let lost = before - health(&t, id);
    assert_eq!(lost, 2.0, "burning hurts once a second");
    t.tell_of_players();
    assert!(t.players[&id].snap.look.on_fire, "others see the player burn");
}

#[test]
fn water_puts_burning_players_out() {
    let mut t = sim("env-water");
    floor(&mut t, 0);
    let (id, mut rx) = join(&mut t, [0.5, 1.0, 0.5]);
    t.players.get_mut(&id).unwrap().env.fire = 100;
    t.set_block_flags([0, 1, 0], st("water", &[("level", "0")]), 2);
    tick(&mut t, id, 1);
    assert_eq!(t.players[&id].env.fire, -20, "water puts the fire out");
    // Bedrock has a hiss at mid-height and smoke at the corner of the box (tools/bedrock_diff, `harm`).
    let (mut hiss, mut smoke) = (Vec::new(), Vec::new());
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::LevelSound { name: "fizz", pos, entity: "", .. } => hiss.push(*pos),
            Event::BedrockLevelEvent { id: 2029, data: 513, pos } => smoke.push(*pos),
            Event::Sound { bedrock, .. } => assert_eq!(*bedrock, ""),
            _ => {}
        }
    }
    assert_eq!((hiss.len(), smoke), (1, vec![[0.5 - 0.6_f32 as f64 / 2.0, 1.0, 0.5 - 0.6_f32 as f64 / 2.0].map(|v| v as f32)]));
    assert!((hiss[0][1] - 1.9).abs() < 1e-6);
}

#[test]
fn fire_blocks_ignite_after_a_second() {
    let mut t = sim("env-fire");
    floor(&mut t, 0);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    tick(&mut t, id, 1);
    t.set_block_flags([0, 1, 0], st("fire", &[]), 2);
    tick(&mut t, id, 1);
    assert_eq!(health(&t, id), 19.0, "fire does 1 damage");
    assert!(t.players[&id].env.fire < 0, "not burning yet");
    tick(&mut t, id, 20);
    assert!(t.players[&id].env.fire > 100, "standing in fire sets the player alight");
    // A new body has no such second (its count starts at 0).
    let (new, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    tick(&mut t, new, 1);
    assert!(t.players[&new].env.fire > 100);
}

#[test]
fn creative_players_do_not_burn() {
    let mut t = sim("env-creative");
    floor(&mut t, 0);
    t.set_block_flags([0, 1, 0], st("lava", &[("level", "0")]), 2);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    t.players.get_mut(&id).unwrap().gamemode = 1;
    tick(&mut t, id, 5);
    assert_eq!(health(&t, id), 20.0);
    assert!(t.players[&id].env.fire <= 1, "invulnerable players burn for a tick at most");
}

/// Eyes are under water up to its surface, 8/9 of a block, or the whole block below a
/// ceiling (`getHeightForCamera`).
#[test]
fn eyes_go_under_at_the_surface() {
    let mut t = sim("env-eyes");
    floor(&mut t, 0);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    t.set_block_flags([0, 2, 0], st("water", &[("level", "0")]), 2);
    let under = |t: &mut Sim, eye: f64| {
        t.players.get_mut(&id).unwrap().snap.pos.y = eye - 1.62;
        let p = &t.players[&id];
        t.player_eye_in_water(p)
    };
    assert!(under(&mut t, 2.88) && !under(&mut t, 2.9));
    t.set_block_flags([0, 3, 0], st("stone", &[]), 2);
    assert!(under(&mut t, 2.9) && under(&mut t, 2.99) && !under(&mut t, 3.01));
}

#[test]
fn players_drown_after_their_breath_runs_out() {
    let mut t = sim("env-drown");
    floor(&mut t, 0);
    for y in 1..=3 {
        t.set_block_flags([0, y, 0], st("water", &[("level", "0")]), 2);
    }
    let (id, mut rx) = join(&mut t, [0.5, 1.0, 0.5]);
    tick(&mut t, id, 300);
    assert_eq!(t.players[&id].env.air, 0);
    assert_eq!(health(&t, id), 20.0, "no damage while there is breath left");
    tick(&mut t, id, 20);
    assert_eq!(health(&t, id), 18.0, "drowning does 2 damage");
    let mut airs = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::Air { air } = *e {
            airs.push(air);
        }
    }
    assert!(airs.contains(&150) && airs.contains(&-19), "the client hears its breath");
    // Back in the air, breath comes back 4 a tick.
    for y in 1..=3 {
        t.set_block_flags([0, y, 0], ids::AIR, 2);
    }
    tick(&mut t, id, 10);
    assert_eq!(t.players[&id].env.air, 40);
}

#[test]
fn water_breathing_keeps_the_breath() {
    let mut t = sim("env-breath");
    floor(&mut t, 0);
    for y in 1..=3 {
        t.set_block_flags([0, y, 0], st("water", &[("level", "0")]), 2);
    }
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    t.add_effect(id, effect::Effect::new(effect::WATER_BREATHING, 1000, 0));
    tick(&mut t, id, 100);
    assert_eq!(t.players[&id].env.air, 300);
}

#[test]
fn heads_inside_blocks_suffocate() {
    let mut t = sim("env-wall");
    floor(&mut t, 0);
    t.set_block_flags([0, 2, 0], st("stone", &[]), 2);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    tick(&mut t, id, 1);
    assert_eq!(health(&t, id), 19.0);
    // Glass is not a suffocating block.
    t.set_block_flags([0, 2, 0], st("glass", &[]), 2);
    t.players.get_mut(&id).unwrap().invulnerable = 0;
    tick(&mut t, id, 1);
    assert_eq!(health(&t, id), 19.0);
}

#[test]
fn cactus_berries_and_magma_hurt() {
    let mut t = sim("env-hurt");
    floor(&mut t, 0);
    t.set_block_flags([0, 1, 0], st("cactus", &[]), 2);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    tick(&mut t, id, 1);
    assert_eq!(health(&t, id), 19.0, "cactus pricks");

    // A berry bush only hurts players moving through it.
    t.set_block_flags([0, 1, 0], st("sweet_berry_bush", &[("age", "2")]), 2);
    let p = t.players.get_mut(&id).unwrap();
    p.health = 20.0;
    p.invulnerable = 0;
    tick(&mut t, id, 5);
    assert_eq!(health(&t, id), 20.0, "standing still in a bush is safe");
    t.moved(id, Pos { x: 0.6, y: 1.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: true });
    tick(&mut t, id, 1);
    assert_eq!(health(&t, id), 19.0, "walking through a bush pokes");

    // Magma burns unless the player sneaks.
    t.set_block_flags([0, 1, 0], ids::AIR, 2);
    t.set_block_flags([0, 0, 0], st("magma_block", &[]), 2);
    let p = t.players.get_mut(&id).unwrap();
    p.health = 20.0;
    p.invulnerable = 0;
    p.env.sneaking = true;
    tick(&mut t, id, 15);
    assert_eq!(health(&t, id), 20.0, "careful steps don't burn");
    t.players.get_mut(&id).unwrap().env.sneaking = false;
    tick(&mut t, id, 1);
    assert_eq!(health(&t, id), 19.0, "magma burns");
}

#[test]
fn powder_snow_freezes_and_slows() {
    let mut t = sim("env-freeze");
    floor(&mut t, 0);
    t.set_block_flags([0, 1, 0], st("powder_snow", &[]), 2);
    t.set_block_flags([0, 2, 0], st("powder_snow", &[]), 2);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    let speed = t.players[&id].attr(crate::game::attribute::MOVEMENT_SPEED);
    tick(&mut t, id, 70);
    t.tell_of_players();
    let p = &t.players[&id];
    assert_eq!(p.env.frozen, 70);
    assert!(p.attr(crate::game::attribute::MOVEMENT_SPEED) < speed, "freezing slows the player");
    assert_eq!(p.snap.look.frozen, 70, "others see the player shiver");
    // Fully frozen after 140 ticks, then 1 damage every 2 seconds.
    tick(&mut t, id, 120);
    assert_eq!(t.players[&id].env.frozen, 140);
    assert_eq!(health(&t, id), 19.0, "frozen players take damage every 2 seconds");
    // Leather boots keep the cold out; out of the snow the player thaws 2 a tick.
    t.set_block_flags([0, 1, 0], ids::AIR, 2);
    t.set_block_flags([0, 2, 0], ids::AIR, 2);
    tick(&mut t, id, 10);
    assert_eq!(t.players[&id].env.frozen, 120);
}

#[test]
fn burning_players_melt_powder_snow() {
    let mut t = sim("env-melt");
    floor(&mut t, 0);
    t.set_block_flags([0, 1, 0], st("powder_snow", &[]), 2);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    t.players.get_mut(&id).unwrap().env.fire = 100;
    tick(&mut t, id, 1);
    assert_eq!(t.bs([0, 1, 0]), ids::AIR, "the snow melts");
    assert_eq!(t.players[&id].env.fire, -20, "and puts the fire out");
}

#[test]
fn fire_damage_game_rule_and_fire_resistance() {
    let mut t = sim("env-rules");
    floor(&mut t, 0);
    t.set_block_flags([0, 1, 0], st("lava", &[("level", "0")]), 2);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    t.rules.set("fire_damage", 0);
    tick(&mut t, id, 1);
    assert_eq!(health(&t, id), 20.0, "fire_damage false");
    t.rules.set("fire_damage", 1);
    t.add_effect(id, effect::Effect::new(effect::FIRE_RESISTANCE, 1000, 0));
    tick(&mut t, id, 5);
    assert_eq!(health(&t, id), 20.0, "fire resistance");
}

#[test]
fn burning_to_death_says_so() {
    let mut t = sim("env-death");
    floor(&mut t, 0);
    let (id, mut rx) = join(&mut t, [0.5, 1.0, 0.5]);
    let p = t.players.get_mut(&id).unwrap();
    p.health = 1.0;
    p.env.fire = 40;
    tick(&mut t, id, 1);
    assert!(t.players[&id].dead);
    let (mut msg, mut blows, mut died) = (None, Vec::new(), 0);
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::YouDied { message, .. } => msg = Some(message.to_plain()),
            Event::Hurt { deadly, .. } => blows.push(*deadly),
            Event::Died { .. } => died += 1,
            _ => {}
        }
    }
    assert_eq!(msg.as_deref(), Some("p1000 burned to death"));
    assert_eq!((blows, died), (vec![true], 1), "Bedrock shows the death alone, to the dead player too");
}

/// What Bedrock is not told as a blow (tools/bedrock_diff, `harm`): only what truly kills.
#[test]
fn a_totem_makes_a_deadly_blow_a_blow() {
    let mut t = sim("env-totem");
    let (id, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let deadly = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>| {
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::Hurt { deadly, .. } => out.push(*deadly),
                Event::MobUpdates(l) => out.extend(l.iter().filter_map(|u| if let crate::game::mob::track::MobUpdate::Damage { deadly, .. } = u { Some(*deadly) } else { None })),
                _ => {}
            }
        }
        out
    };
    t.players.get_mut(&id).unwrap().inv.slots[crate::game::inventory::OFFHAND] = ItemStack::new(items::item_id("totem_of_undying").unwrap(), 1);
    t.hurt(id, 50.0, DamageKind::Magic, None, 0.0);
    assert_eq!(deadly(&mut rx), [false], "saved");
    t.players.get_mut(&id).unwrap().invulnerable = 0;
    t.hurt(id, 50.0, DamageKind::Magic, None, 0.0);
    assert_eq!(deadly(&mut rx), [true]);
    let cow = t.summon_nbt("cow", [2.5, -60.0, 0.5], &super::brain_tests::nbt("{NoAI:1b}")).unwrap();
    super::decor_tests::step(&mut t, 2); // (The player sees the cow.)
    for (harm, last) in [(3.0, false), (50.0, true)] {
        if let Some(m) = t.mobs.list.get_mut(&cow) {
            m.invulnerable_time = 0;
        }
        t.hurt_mob_with(cow, harm, crate::game::mob::Damage::of(DamageKind::Magic));
        super::decor_tests::step(&mut t, 1);
        assert_eq!(deadly(&mut rx), [last]);
    }
}

#[test]
fn peace_fills_health_food_and_what_lies_behind_it() {
    let mut t = sim("env-peace");
    let (id, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
    (t.s.difficulty, t.s.natural_regeneration) = (0, true);
    for gamemode in [0, 1] {
        let p = t.players.get_mut(&id).unwrap();
        (p.gamemode, p.age, p.health, p.food, p.saturation, p.exhaustion) = (gamemode, 0, 10.0, 5, 0.0, 0.0);
        for age in 1..=40 {
            t.players.get_mut(&id).unwrap().age = age;
            t.tick_player(id);
        }
        let p = &t.players[&id];
        assert_eq!((p.health, p.food, p.saturation), (12.0, 9, 2.0), "game mode {gamemode}");
    }
}

#[test]
fn swimming_costs_food_by_the_whole_way() {
    let mut t = sim("env-swim");
    let (id, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let at = |y: f64| Pos { x: 0.5, y, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false };
    let p = t.players.get_mut(&id).unwrap();
    (p.stance.swimming, p.env.in_water, p.env.under) = (true, true, true);
    t.movement_stats(id, at(-60.0), at(-62.0), false);
    assert!((t.players[&id].exhaustion - 0.02).abs() < 1.0e-6, "two blocks straight down");
}

/// The order within a player's tick, held to vanilla by tools/parity/player_fuzz.py.
#[test]
fn harm_and_armour_within_a_tick() {
    let mut t = sim("env-order");
    floor(&mut t, 0);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    // Wither does its point of damage in the player's tick, and 10 ticks later the player is
    // still protected: only what a stronger blow does beyond it counts.
    t.add_effect(id, effect::Effect::new(effect::WITHER, 240, 0));
    tick(&mut t, id, 1);
    assert_eq!((health(&t, id), t.players[&id].invulnerable), (19.0, 20));
    tick(&mut t, id, 9);
    t.hurt(id, 5.0, DamageKind::Generic, None, 0.0);
    assert_eq!(health(&t, id), 15.0);
    t.clear_effects(id);
    // Armour counts from the next tick on.
    tick(&mut t, id, 20);
    let plate = ItemStack::new(crate::data::items::item_id("diamond_chestplate").unwrap(), 1);
    let p = t.players.get_mut(&id).unwrap();
    p.health = 20.0;
    p.inv.set(crate::game::inventory::CHEST, plate);
    let hit = |t: &mut TestSim| {
        let p = t.players.get_mut(&id).unwrap();
        (p.health, p.invulnerable) = (20.0, 0);
        t.hurt(id, 4.0, DamageKind::Cactus, None, 0.0);
        20.0 - health(t, id)
    };
    assert_eq!(hit(&mut t), 4.0, "just put on");
    tick(&mut t, id, 1);
    assert!(hit(&mut t) < 3.5, "worn");
}

/// A lower maximum takes the health above it at the end of the tick, an ending effect at once.
#[test]
fn health_above_the_maximum() {
    let mut t = sim("env-max");
    floor(&mut t, 0);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    t.add_effect(id, effect::Effect::new(effect::HEALTH_BOOST, 100, 1));
    t.players.get_mut(&id).unwrap().health = 28.0;
    tick(&mut t, id, 1);
    assert_eq!(health(&t, id), 28.0);
    t.remove_effect(id, effect::HEALTH_BOOST);
    assert_eq!(health(&t, id), 20.0);
    t.console_command("attribute p1000 max_health base set 10", false);
    assert_eq!(health(&t, id), 20.0);
    tick(&mut t, id, 1);
    assert_eq!(health(&t, id), 10.0);
}

/// Fire protection cuts how long everything burns (`burning_time`), down to nothing.
#[test]
fn fire_protection_puts_the_fire_out() {
    let mut t = sim("env-burning-time");
    floor(&mut t, 0);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    let burns = |t: &mut TestSim, value: f64| {
        t.console_command(&format!("attribute p1000 burning_time base set {value}"), false);
        t.players.get_mut(&id).unwrap().env.fire = -20;
        t.ignite_player(id, 80, crate::plugin::FireCause::Other.into());
        t.players[&id].env.fire
    };
    assert_eq!([1.0, 0.4, 0.0].map(|v| burns(&mut t, v)), [80, 32, 0]);
    // A zombie as well.
    t.console_command("summon zombie 2 1 0 {NoAI:1b,attributes:[{id:burning_time,base:0.25}]}", false);
    let z = t.mobs.list.values_mut().next().unwrap();
    crate::game::mob::motion::ignite_for_ticks(z, 80, None);
    assert_eq!(z.fire_ticks, 20);
}

/// What a liquid washes away breaks to be seen by Java players alone (tools/bedrock_diff,
/// `events` with EVENT=change).
#[test]
fn washed_away_is_not_broken_on_bedrock() {
    for liquid in ["water", "lava"] {
        let mut t = sim(&format!("env-wash-{liquid}"));
        let (_id, mut rx) = join(&mut t, [5.5, -60.0, 5.5]);
        t.set_and_update([0, -60, 0], st("torch", &[]));
        t.set_and_update([0, -60, 1], st(liquid, &[("level", "0")]));
        t.run(40);
        let told: Vec<i32> = std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| if let Event::BlockBroken { by, .. } = *e { Some(by) } else { None }).collect();
        assert_eq!(told, [crate::game::JAVA_ONLY], "{liquid}");
    }
}

/// Harm that absorption takes all of leaves health above a maximum lowered in this tick alone.
#[test]
fn absorbed_harm_leaves_health_above_the_maximum() {
    let mut t = sim("env-max-absorbed");
    floor(&mut t, 0);
    let (id, _rx) = join(&mut t, [0.5, 1.0, 0.5]);
    t.players.get_mut(&id).unwrap().absorption = 3.0;
    t.console_command("attribute p1000 max_health base set 10", false);
    assert!(t.hurt(id, 2.0, DamageKind::Generic, None, 0.0));
    assert_eq!((health(&t, id), t.players[&id].absorption), (20.0, 1.0));
    t.players.get_mut(&id).unwrap().invulnerable = 0;
    assert!(t.hurt(id, 2.0, DamageKind::Generic, None, 0.0));
    assert_eq!((health(&t, id), t.players[&id].absorption), (10.0, 0.0), "some of it got through");
}
