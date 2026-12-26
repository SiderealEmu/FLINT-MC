//! Game events, vibrations and sculk blocks on the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::gameevent::{GameCtx, traverse_blocks};
use super::redstone_tests::{TestSim, sim};
use super::update::*;
use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::gameevent::GameEvent;
use crate::nbt::Tag;

fn name_at(s: &Sim, p: P) -> &'static str {
    registry().block_of(s.bs(p)).name
}

/// One game tick of what sculk needs: scheduled ticks, then the block entities.
fn step(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick_level();
        s.refresh_tickers();
        s.tick_listeners();
        s.flush();
    }
}

/// A test world with a player (block entities tick near players) and a block at `p`.
fn with_block(name: &str, p: P, spec: &str) -> (TestSim, i32) {
    let mut s = sim(name);
    let (id, _rx) = join(&mut s, [5.5, -60.0, 0.5]);
    s.command_setblock(p, spec);
    step(&mut s, 1);
    assert!(s.eng.listeners.blocks.contains_key(&p), "the block listens");
    (s, id)
}

fn phase(s: &Sim, p: P) -> &'static str {
    s.prop(p, "sculk_sensor_phase")
}

#[test]
fn traverse_blocks_walks_the_line() {
    let mut seen = Vec::new();
    traverse_blocks([0.5, 0.5, 0.5], [3.5, 0.5, 0.5], |p| {
        seen.push(p);
        false
    });
    assert_eq!(seen, vec![[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0]]);
    let mut n = 0;
    assert!(traverse_blocks([0.5, 0.5, 0.5], [0.5, 4.5, 0.5], |p| {
        n += 1;
        p == [0, 2, 0]
    }));
    assert_eq!(n, 3, "stops at the first hit");
}

#[test]
fn sensor_hears_and_powers_then_cools_down() {
    let p = [0, -60, 0];
    let (mut s, id) = with_block("sensor", p, "sculk_sensor");
    s.command_setblock([0, -60, 1], "comparator[facing=north]");
    // Eating three blocks away: frequency 8, three ticks of travel.
    s.game_event(GameEvent::Eat, [3.5, -60.0, 0.5], GameCtx::by(id));
    step(&mut s, 2);
    assert_eq!(phase(&s, p), "inactive", "still on its way");
    step(&mut s, 1);
    assert_eq!(phase(&s, p), "active");
    // 15 - floor(15 / 8 * 3 blocks).
    assert_eq!(s.prop(p, "power"), "10");
    let st = s.bs(p);
    assert_eq!(s.analog_signal(st, p), 8, "a comparator reads the frequency");
    assert_eq!(s.eng.listeners.blocks[&p].last_frequency, 8);
    // While active it hears nothing else.
    s.game_event(GameEvent::Explode, [1.5, -60.0, 0.5], GameCtx::NONE);
    step(&mut s, 29);
    assert_eq!(phase(&s, p), "active");
    step(&mut s, 1);
    assert_eq!((phase(&s, p), s.prop(p, "power")), ("cooldown", "0"));
    step(&mut s, 10);
    assert_eq!(phase(&s, p), "inactive");
    assert!(s.eng.listeners.blocks[&p].data.idle(), "nothing was picked up while it was busy");
}

#[test]
fn sensor_ignores_sneaking_steps_wool_and_distance() {
    let p = [0, -60, 0];
    let (mut s, id) = with_block("sensor_quiet", p, "sculk_sensor");
    // A sneaking player's steps make no vibration.
    s.players.get_mut(&id).unwrap().env.sneaking = true;
    s.game_event(GameEvent::Step, [2.5, -60.0, 0.5], GameCtx::by(id));
    step(&mut s, 5);
    assert_eq!(phase(&s, p), "inactive");
    // ...but breaking a block is heard even when sneaking.
    s.game_event(GameEvent::BlockDestroy, [2.5, -60.0, 0.5], GameCtx::by(id));
    step(&mut s, 3);
    assert_eq!(phase(&s, p), "active");
    step(&mut s, 45);
    assert_eq!(phase(&s, p), "inactive");
    s.players.get_mut(&id).unwrap().env.sneaking = false;
    // Steps on wool are dampened.
    let wool = registry().block("white_wool").unwrap().default;
    s.game_event(GameEvent::Step, [2.5, -60.0, 0.5], GameCtx::by_block(Some(id), wool));
    step(&mut s, 5);
    assert_eq!(phase(&s, p), "inactive");
    // Wool in the way blocks the vibration.
    s.command_setblock([1, -60, 0], "white_wool");
    s.game_event(GameEvent::Eat, [3.5, -60.0, 0.5], GameCtx::by(id));
    step(&mut s, 6);
    assert_eq!(phase(&s, p), "inactive");
    s.command_setblock([1, -60, 0], "air");
    // Out of the sensor's eight blocks.
    s.game_event(GameEvent::Eat, [9.5, -60.0, 0.5], GameCtx::by(id));
    step(&mut s, 12);
    assert_eq!(phase(&s, p), "inactive");
    // Its own placing and breaking is not heard.
    s.game_event(GameEvent::BlockPlace, [0.5, -59.5, 0.5], GameCtx::by(id));
    step(&mut s, 3);
    assert_eq!(phase(&s, p), "inactive");
    // A spectator is not heard at all.
    s.players.get_mut(&id).unwrap().gamemode = 3;
    s.game_event(GameEvent::Eat, [3.5, -60.0, 0.5], GameCtx::by(id));
    step(&mut s, 6);
    assert_eq!(phase(&s, p), "inactive");
}

#[test]
fn nearest_vibration_of_a_tick_wins() {
    let p = [0, -60, 0];
    let (mut s, _) = with_block("sensor_pick", p, "sculk_sensor");
    s.game_event(GameEvent::Explode, [4.5, -60.0, 0.5], GameCtx::NONE);
    s.game_event(GameEvent::Eat, [2.5, -60.0, 0.5], GameCtx::NONE);
    s.game_event(GameEvent::Drink, [3.5, -60.0, 0.5], GameCtx::NONE);
    step(&mut s, 2);
    assert_eq!(phase(&s, p), "active");
    assert_eq!(s.eng.listeners.blocks[&p].last_frequency, 8);
    // 15 - floor(15 / 8 * 2).
    assert_eq!(s.prop(p, "power"), "12");
}

#[test]
fn calibrated_sensor_filters_by_its_back_signal() {
    let p = [0, -60, 0];
    // Facing north: the comparison signal comes in from the south.
    let (mut s, _) = with_block("calibrated", p, "calibrated_sculk_sensor[facing=north]");
    s.command_setblock([0, -60, 2], "redstone_block");
    s.command_setblock([0, -60, 1], "redstone_wire[power=8,north=side,south=side]");
    step(&mut s, 2);
    let back = s.get_signal([0, -60, 1], SOUTH);
    assert!(back > 0, "the wire powers the back");
    // Only the frequency of the back signal gets through: 15 from the block next to the
    // wire means frequency 15 (block destroy).
    s.game_event(GameEvent::Eat, [3.5, -60.0, 0.5], GameCtx::NONE);
    step(&mut s, 5);
    assert_eq!(phase(&s, p), "inactive", "the wrong frequency (signal {back})");
    let wanted = crate::game::gameevent::ALL.iter().copied().find(|e| e.frequency() as i32 == back).unwrap();
    s.game_event(wanted, [3.5, -60.0, 0.5], GameCtx::NONE);
    step(&mut s, 4);
    assert_eq!(phase(&s, p), "active");
    // Active for ten ticks only, and no signal out of the back.
    let st = s.bs(p);
    assert_eq!(s.signal(st, p, NORTH), 0, "nothing out of the side the comparison comes in");
    assert!(s.signal(st, p, EAST) > 0);
    step(&mut s, 10);
    assert_eq!(phase(&s, p), "cooldown");
}

#[test]
fn calibrated_sensor_hears_sixteen_blocks() {
    let p = [0, -60, 0];
    let (mut s, _) = with_block("calibrated_far", p, "calibrated_sculk_sensor[facing=north]");
    s.game_event(GameEvent::Eat, [14.5, -60.0, 0.5], GameCtx::NONE);
    step(&mut s, 14);
    assert_eq!(phase(&s, p), "active");
    // 15 - floor(15 / 16 * 14).
    assert_eq!(s.prop(p, "power"), "2");
}

#[test]
fn amethyst_next_to_a_sensor_resonates() {
    let p = [0, -60, 0];
    let (mut s, _) = with_block("resonate", p, "sculk_sensor");
    s.command_setblock([1, -60, 0], "amethyst_block");
    // A second sensor out of the first event's reach hears the amethyst.
    let far = [9, -60, 0];
    s.command_setblock(far, "sculk_sensor");
    step(&mut s, 1);
    let (_, mut told) = join(&mut s, [5.5, -60.0, 0.5]);
    s.game_event(GameEvent::Eat, [-2.5, -60.0, 0.5], GameCtx::NONE);
    step(&mut s, 3);
    assert_eq!(phase(&s, p), "active");
    assert_eq!(phase(&s, far), "inactive");
    let mut hums = Vec::new();
    while let Ok(e) = told.try_recv() {
        if let Event::BedrockLevelEvent { pos, id: 1067, data } = &*e {
            hums.push((*pos, *data));
        }
    }
    assert_eq!(hums, [([1.0, -60.0, 0.0], 1000)], "Bedrock hears its pitch in thousandths");
    step(&mut s, 9);
    assert_eq!(phase(&s, far), "active", "the resonance travelled eight blocks");
    assert_eq!(s.eng.listeners.blocks[&far].last_frequency, 8, "resonate_8 carries the frequency on");
}

#[test]
fn standing_on_a_sensor_sets_it_off() {
    let p = [0, -60, 0];
    let (mut s, id) = with_block("sensor_step", p, "sculk_sensor");
    let pl = s.players.get_mut(&id).unwrap();
    pl.snap.pos = Pos { x: 0.5, y: -59.5, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: true };
    pl.melee.grounded = true;
    // Even sneaking: `stepOn` schedules the vibration without asking.
    s.players.get_mut(&id).unwrap().env.sneaking = true;
    s.player_environment(id);
    step(&mut s, 2);
    assert_eq!(phase(&s, p), "active");
    assert_eq!(s.eng.listeners.blocks[&p].last_frequency, 1, "a step");
}

#[test]
fn sensor_state_is_saved_in_vanilla_form() {
    let p = [0, -60, 0];
    let (mut s, id) = with_block("sensor_save", p, "sculk_sensor");
    s.game_event(GameEvent::Eat, [6.5, -60.0, 0.5], GameCtx::by(id));
    step(&mut s, 2);
    s.store_listeners();
    let be = s.world.block_entity(0, -60, 0).unwrap();
    assert_eq!(be.str("id"), Some("minecraft:sculk_sensor"));
    let l = be.compound("listener").unwrap();
    assert_eq!(l.compound("event").unwrap().str("game_event"), Some("minecraft:eat"));
    assert!(l.int("event_delay").unwrap() > 0);
    assert!(matches!(l.compound("event").unwrap().get("source"), Some(Tag::IntArray(a)) if a.len() == 4));
    // Out of range and back: the vibration goes on where it was.
    s.listener_left(p);
    assert!(s.eng.listeners.blocks.is_empty());
    step(&mut s, 1);
    assert!(s.eng.listeners.blocks[&p].data.current.is_some(), "read back from the chunk");
    step(&mut s, 6);
    assert_eq!(phase(&s, p), "active");
    s.store_listeners();
    assert_eq!(s.world.block_entity(0, -60, 0).unwrap().int("last_vibration_frequency"), Some(8));
}

#[test]
fn replaced_sensor_forgets_what_it_heard() {
    let p = [0, -60, 0];
    let (mut s, _) = with_block("sensor_replace", p, "sculk_sensor");
    s.game_event(GameEvent::Eat, [3.5, -60.0, 0.5], GameCtx::NONE);
    s.command_setblock(p, "stone");
    assert!(s.eng.listeners.blocks.is_empty());
    assert!(s.eng.listeners.is_empty());
    step(&mut s, 5);
    s.command_setblock(p, "sculk_sensor");
    step(&mut s, 5);
    assert_eq!(phase(&s, p), "inactive");
    assert!(s.eng.listeners.blocks[&p].data.idle());
}

fn shriek(s: &mut Sim, p: P, id: i32) {
    let st = s.bs(p);
    s.sculk_step_on(p, st, id);
}

#[test]
fn shrieker_warns_then_summons_a_warden() {
    let p = [0, -60, 0];
    let (mut s, id) = with_block("shrieker", p, "sculk_shrieker[can_summon=true]");
    let warden = crate::game::mob::types_gen::id::WARDEN;
    let wardens = |s: &Sim| s.mobs.list.values().filter(|m| m.ty == warden && !m.removed).count();
    for level in 1..=4 {
        shriek(&mut s, p, id);
        assert_eq!(s.prop(p, "shrieking"), "true", "warning {level}");
        assert_eq!(s.players[&id].warden.warning_level, level);
        assert_eq!(s.eng.listeners.blocks[&p].warning_level, level);
        // Stepping on it again while it shrieks does nothing.
        shriek(&mut s, p, id);
        assert_eq!(s.players[&id].warden.warning_level, level);
        step(&mut s, 89);
        assert_eq!(s.prop(p, "shrieking"), "true");
        assert_eq!(wardens(&s), 0);
        step(&mut s, 1);
        assert_eq!(s.prop(p, "shrieking"), "false");
        assert!(s.players[&id].effects.iter().any(|e| e.id == crate::game::effect::DARKNESS), "darkness after warning {level}");
        if level < 4 {
            assert_eq!(wardens(&s), 0, "only heard at warning {level}");
            // Ten seconds before the next warning counts.
            shriek(&mut s, p, id);
            assert_eq!(s.prop(p, "shrieking"), "false", "on cooldown");
            for _ in 0..200 {
                s.player_event_tick(id);
            }
        }
    }
    assert_eq!(wardens(&s), 1, "the fourth warning brings the warden");
    let w = s.mobs.list.values().find(|m| m.ty == warden).unwrap();
    assert!((w.pos[0] - 0.5).abs() <= 5.0 && (w.pos[2] - 0.5).abs() <= 5.0 && w.pos[1] == -60.0, "on the ground near the shrieker: {:?}", w.pos);
    // With a warden about, shriekers stay quiet.
    for _ in 0..200 {
        s.player_event_tick(id);
    }
    shriek(&mut s, p, id);
    assert_eq!(s.prop(p, "shrieking"), "false");
}

#[test]
fn shrieker_without_can_summon_only_shrieks() {
    let p = [0, -60, 0];
    let (mut s, id) = with_block("shrieker_placed", p, "sculk_shrieker");
    shriek(&mut s, p, id);
    assert_eq!(s.prop(p, "shrieking"), "true");
    assert_eq!(s.players[&id].warden.warning_level, 0, "a placed shrieker warns nobody");
    step(&mut s, 90);
    assert_eq!(s.prop(p, "shrieking"), "false");
    assert!(s.players[&id].effects.is_empty());
    // A mob on it does not set it off.
    let pig = s.summon("pig", [0.5, -59.5, 0.5]).unwrap();
    shriek(&mut s, p, pig);
    assert_eq!(s.prop(p, "shrieking"), "false");
}

#[test]
fn shrieker_hears_a_sensor_set_off_by_a_player() {
    let p = [0, -60, 0];
    let (mut s, id) = with_block("shrieker_hears", p, "sculk_shrieker[can_summon=true]");
    let sensor = [3, -60, 0];
    s.command_setblock(sensor, "sculk_sensor");
    step(&mut s, 1);
    // Not a player: the sensor clicks, the shrieker stays quiet.
    s.game_event(GameEvent::Explode, [5.5, -60.0, 0.5], GameCtx::NONE);
    step(&mut s, 3);
    assert_eq!(phase(&s, sensor), "active");
    step(&mut s, 6);
    assert_eq!(s.prop(p, "shrieking"), "false");
    step(&mut s, 45);
    assert_eq!(phase(&s, sensor), "inactive");
    // A player: the tendrils' clicking carries the player on to the shrieker.
    s.game_event(GameEvent::Eat, [5.5, -60.0, 0.5], GameCtx::by(id));
    step(&mut s, 3);
    assert_eq!(phase(&s, sensor), "active");
    step(&mut s, 4);
    assert_eq!(s.prop(p, "shrieking"), "true");
    assert_eq!(s.players[&id].warden.warning_level, 1);
}

#[test]
fn warden_warnings_are_shared_and_saved() {
    let p = [0, -60, 0];
    let (mut s, a) = with_block("warnings", p, "sculk_shrieker[can_summon=true]");
    let (b, _rx) = join(&mut s, [3.5, -60.0, 3.5]);
    s.players.get_mut(&b).unwrap().warden.warning_level = 2;
    shriek(&mut s, p, a);
    assert_eq!(s.players[&a].warden.warning_level, 3, "the highest level nearby goes up for everyone");
    assert_eq!(s.players[&b].warden.warning_level, 3);
    let nbt = s.players[&a].to_nbt();
    let t = nbt.compound("warden_spawn_tracker").unwrap();
    assert_eq!((t.int("warning_level"), t.int("cooldown_ticks"), t.int("ticks_since_last_warning")), (Some(3), Some(200), Some(0)));
}

fn sculk_blocks(s: &Sim, r: i32) -> (usize, usize) {
    let (mut sculk, mut veins) = (0, 0);
    for x in -r..=r {
        for y in -63..=-58 {
            for z in -r..=r {
                match name_at(s, [x, y, z]) {
                    "sculk" => sculk += 1,
                    "sculk_vein" => veins += 1,
                    _ => {}
                }
            }
        }
    }
    (sculk, veins)
}

#[test]
fn catalyst_turns_a_death_into_sculk() {
    let p = [0, -60, 0];
    let (mut s, id) = with_block("catalyst", p, "sculk_catalyst");
    let pig = s.summon("pig", [3.5, -60.0, 0.5]).unwrap();
    let (_, mut seen) = join(&mut s, [8.5, -60.0, 0.5]);
    let (other, mut told) = join(&mut s, [8.5, -60.0, 0.5]);
    s.players.get_mut(&other).unwrap().snap.edition = Edition::Bedrock;
    s.hurt_mob(pig, 100.0, DamageKind::PlayerAttack, Some(id));
    assert_eq!(s.prop(p, "bloom"), "true");
    let soul = crate::game::particle::by_name("minecraft:sculk_soul").unwrap();
    let mut souls = 0;
    while let Ok(e) = seen.try_recv() {
        if let Event::Cmd(c) = &*e
            && let CmdEvent::Particle { particle, count, .. } = &**c
            && particle.ty == soul
        {
            souls += count;
        }
    }
    assert_eq!(souls, 2, "two souls rise from it");
    assert!(s.entities.values().all(|e| !matches!(e.body, Body::Xp { .. })), "the catalyst took the experience");
    let l = &s.eng.listeners.blocks[&p];
    assert_eq!(l.cursors.len(), 1);
    assert_eq!(l.cursors[0].pos, [3, -60, 0]);
    assert!((1..=3).contains(&l.cursors[0].charge), "a pig's experience");
    let charge = l.cursors[0].charge;
    step(&mut s, 8);
    assert_eq!(s.prop(p, "bloom"), "false");
    step(&mut s, 200);
    let (sculk, veins) = sculk_blocks(&s, 8);
    assert!(sculk + veins > 0, "sculk grew where the pig died");
    assert!(s.eng.listeners.blocks[&p].cursors.is_empty(), "a small charge is used up");
    // Bedrock hears of the bloom, the charge on its way and its end, and makes the rest itself.
    let mut events = Vec::new();
    while let Ok(e) = told.try_recv() {
        match &*e {
            Event::BedrockLevelEventNbt { id: id @ 2036..=2038, .. } => events.push(*id),
            Event::Cmd(c) if matches!(&**c, CmdEvent::Particle { particle, .. } if particle.ty == soul) => panic!("souls twice"),
            Event::LevelSound { name, .. } => assert!(!name.contains("bloom"), "the bloom twice"),
            _ => {}
        }
    }
    assert_eq!((events.first(), events.last()), (Some(&2036), Some(&2038)), "{events:?}");
    // (A charge of one may be used up before it has gone anywhere.)
    assert!(charge == 1 || events.contains(&2037), "{charge}: {events:?}");
}

#[test]
fn far_death_drops_experience_as_usual() {
    let p = [0, -60, 0];
    let (mut s, id) = with_block("catalyst_far", p, "sculk_catalyst");
    let pig = s.summon("pig", [12.5, -60.0, 0.5]).unwrap();
    s.hurt_mob(pig, 100.0, DamageKind::PlayerAttack, Some(id));
    assert_eq!(s.prop(p, "bloom"), "false");
    assert!(s.entities.values().any(|e| matches!(e.body, Body::Xp { .. })), "out of the catalyst's eight blocks");
    assert!(s.eng.dying.is_none());
}

#[test]
fn big_charges_spread_sculk_and_grow_sensors() {
    let p = [0, -60, 0];
    let (mut s, _) = with_block("catalyst_big", p, "sculk_catalyst");
    // Stone to spread into (the flat world's dirt and grass are replaceable too).
    for x in -8..=8 {
        for z in -8..=8 {
            s.command_setblock([x, -61, z], "stone");
        }
    }
    step(&mut s, 1);
    // A charge mostly walks through veins and only now and then through a sculk block
    // with open air above, where sensors and shriekers grow: about one run in thirty
    // grows none, so a few more charges are sent before that counts as a failure.
    let mut growths = 0;
    for round in 0..5 {
        let l = s.eng.listeners.blocks.get_mut(&p).unwrap();
        l.cursors.clear();
        super::sculk::add_cursors(&mut l.cursors, [6, -60, 0], 3000);
        assert_eq!(l.cursors.len(), 3, "1000 charge in each");
        s.eng.listeners.queue(p);
        step(&mut s, 3000);
        let (sculk, veins) = sculk_blocks(&s, 16);
        assert!(sculk > 20, "{sculk} sculk blocks");
        assert!(veins > 0 || round > 0, "{veins} veins around them");
        growths = 0;
        for x in -16..=16 {
            for z in -16..=16 {
                let n = name_at(&s, [x, -60, z]);
                if n == "sculk_sensor" || n == "sculk_shrieker" {
                    growths += 1;
                    assert_eq!(name_at(&s, [x, -61, z]), "sculk", "growths stand on sculk");
                    assert_ne!(s.prop([x, -60, z], "can_summon"), "true", "grown shriekers summon nothing");
                    let d2 = x * x + z * z + 1;
                    assert!(d2 >= 16, "none within four blocks of the catalyst");
                }
            }
        }
        if growths > 0 {
            break;
        }
    }
    assert!(growths > 0, "sensors or shriekers grew");
    // The charges are saved with the catalyst.
    let l = s.eng.listeners.blocks.get_mut(&p).unwrap();
    super::sculk::add_cursors(&mut l.cursors, [6, -60, 0], 5);
    l.dirty = true;
    s.store_listeners();
    let be = s.world.block_entity(0, -60, 0).unwrap();
    let saved = be.list("cursors").unwrap();
    let c = saved.last().unwrap().as_compound().unwrap();
    assert_eq!(c.int("charge"), Some(5));
    assert!(c.get("decay_delay").is_none() && c.get("update_delay").is_none(), "vanilla leaves out what is as ever");
    assert!(matches!(c.get("pos"), Some(Tag::IntArray(a)) if a == &vec![6, -60, 0]));
    assert_eq!(super::sculk::load_cursors(Some(&be)), s.eng.listeners.blocks[&p].cursors);
}

#[test]
fn veins_let_go_when_their_block_goes() {
    let mut s = sim("vein_shape");
    s.command_setblock([0, -60, 0], "stone");
    s.command_setblock([1, -60, 0], "sculk_vein[west=true,down=true]");
    assert_eq!(name_at(&s, [1, -60, 0]), "sculk_vein");
    s.set_and_update([0, -60, 0], crate::data::generated::AIR);
    assert_eq!((s.prop([1, -60, 0], "west"), s.prop([1, -60, 0], "down")), ("false", "true"));
    s.set_and_update([1, -61, 0], crate::data::generated::AIR);
    assert_eq!(name_at(&s, [1, -60, 0]), "air", "no face left");
    // Glow lichen is the same kind of block.
    s.command_setblock([4, -60, 0], "glow_lichen[down=true]");
    s.set_and_update([4, -61, 0], crate::data::generated::AIR);
    assert_eq!(name_at(&s, [4, -60, 0]), "air");
}

#[test]
fn mobs_make_step_and_landing_events() {
    let p = [0, -60, 0];
    let (mut s, _) = with_block("mob_events", p, "sculk_sensor");
    // A pig dropped from two blocks up lands next to the sensor.
    s.summon("pig", [2.5, -58.0, 0.5]).unwrap();
    for _ in 0..40 {
        s.tick_mobs();
        step(&mut s, 1);
        if phase(&s, p) == "active" {
            break;
        }
    }
    assert_eq!(phase(&s, p), "active", "the landing was heard");
    assert_eq!(s.eng.listeners.blocks[&p].last_frequency, 2, "hit_ground");
}

#[test]
fn veins_and_lichen_are_placed_face_by_face() {
    let mut s = sim("vein_place");
    let (id, _rx) = join(&mut s, [5.5, -60.0, 0.5]);
    let sel = s.players[&id].inv.selected;
    let p = [3, -60, 0];
    // On top of the grass: the face underneath.
    s.players.get_mut(&id).unwrap().inv.set(sel, super::redstone_tests::stack("sculk_vein", 8));
    s.use_item_on(id, 0, 3, -61, 0, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(name_at(&s, p), "sculk_vein");
    assert_eq!((s.prop(p, "down"), s.prop(p, "east"), s.prop(p, "up")), ("true", "false", "false"));
    // A second one clicked into the same block, looking east at a stone: that face too.
    s.command_setblock([4, -60, 0], "stone");
    s.players.get_mut(&id).unwrap().snap.pos.yaw = -90.0;
    s.use_item_on(id, 0, 3, -60, 0, 1, [0.5, 0.1, 0.5], false);
    assert_eq!((s.prop(p, "down"), s.prop(p, "east"), s.prop(p, "west")), ("true", "true", "false"));
    assert_eq!(s.players[&id].inv.slots[sel].count, 6);
    // Nothing to hold on to in mid-air: no placement against a face that is not full.
    s.command_setblock([8, -60, 0], "oak_fence");
    s.use_item_on(id, 0, 8, -60, 0, 5, [1.0, 0.5, 0.5], false);
    assert_eq!(name_at(&s, [9, -60, 0]), "sculk_vein", "it takes the ground under it instead");
    assert_eq!((s.prop([9, -60, 0], "down"), s.prop([9, -60, 0], "west")), ("true", "false"));
    // Glow lichen goes the same way, waterlogged in a water source.
    s.command_setblock([3, -60, 3], "water");
    s.players.get_mut(&id).unwrap().inv.set(sel, super::redstone_tests::stack("glow_lichen", 1));
    s.use_item_on(id, 0, 3, -61, 3, 1, [0.5, 1.0, 0.5], false);
    assert_eq!(name_at(&s, [3, -60, 3]), "glow_lichen");
    assert_eq!((s.prop([3, -60, 3], "down"), s.prop([3, -60, 3], "waterlogged")), ("true", "true"));
}

/// Sensors have their turns in the order they were put down, as all block entities have. Here the one that
/// goes quiet last decides whether a dispenser hears that its power is gone: the upper one reaches it only
/// through the block between them.
#[test]
fn sensors_go_in_the_order_they_were_put_down() {
    let (dispenser, side, top) = ([0, -60, 0], [0, -59, 1], [0, -57, 0]);
    for (order, stays) in [([top, side], "false"), ([side, top], "true")] {
        let mut s = sim(&format!("sensors-{stays}"));
        let (_id, _rx) = join(&mut s, [5.5, -60.0, 5.5]);
        s.command_setblock(dispenser, "dispenser[facing=up]");
        s.command_setblock([0, -58, 0], "dispenser[facing=up]");
        for p in order {
            s.command_setblock(p, "sculk_sensor");
        }
        step(&mut s, 1);
        s.game_event(GameEvent::Explode, [3.5, -57.5, 1.0], GameCtx::NONE);
        step(&mut s, 3);
        assert_eq!((phase(&s, side), phase(&s, top), s.prop(dispenser, "triggered")), ("active", "active", "true"));
        step(&mut s, 30);
        assert_eq!((phase(&s, side), phase(&s, top)), ("cooldown", "cooldown"));
        assert_eq!(s.prop(dispenser, "triggered"), stays, "put down {order:?}");
    }
}
