//! Axolotls, frogs and tadpoles (mob/kinds/axolotl.rs, frog.rs) on the flat test world
//! (players stand at y = -60 on grass).

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::water_mob_tests::{calm, held, hold, nbt, of_type, run, sounds, tank};
use super::*;
use crate::game::effect::{self, Effect};
use crate::game::mob::brain::{Mem, Tracker};
use crate::game::mob::data::pose;
use crate::game::mob::kinds::axolotl;
use crate::game::mob::types_gen::{id as ty, meta};

/// Run until `done`, `max` ticks at most.
fn until(s: &mut Sim, max: u32, mut done: impl FnMut(&mut Sim) -> bool) -> bool {
    for _ in 0..max {
        run(s, 1);
        if done(s) {
            return true;
        }
    }
    false
}

fn gone(t: &Sim, id: i32) -> bool {
    t.mobs.list.get(&id).is_none_or(|m| m.dead || m.removed)
}

fn place(t: &mut Sim, p: i32, at: [f64; 3]) {
    let pl = t.players.get_mut(&p).unwrap();
    (pl.snap.pos.x, pl.snap.pos.y, pl.snap.pos.z) = (at[0], at[1], at[2]);
}

#[test]
fn an_axolotl_hunts_once_every_two_minutes_but_always_fights_drowned() {
    let mut t = sim("axolotl-hunt");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    tank(&mut t, 3);
    let a = t.summon_nbt("axolotl", [2.5, -59.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let cod = t.summon_nbt("cod", [6.5, -59.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    assert!(until(&mut t, 12000, |t| gone(t, cod)), "it caught the cod");
    run(&mut t, 5);
    assert!(t.mobs.list[&a].ai.mind.has(Mem::HasHuntingCooldown));
    let cod = t.summon_nbt("cod", [6.5, -59.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    run(&mut t, 600);
    assert!(!gone(&t, cod), "it has had enough for now");
    let d = t.summon_nbt("drowned", [6.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b,Health:4.0f}")).unwrap();
    assert!(until(&mut t, 2000, |t| gone(t, d)), "drowned are always fought");
}

#[test]
fn a_hurt_axolotl_plays_dead_in_water() {
    let mut t = sim("axolotl-dead");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    tank(&mut t, 2);
    let a = t.summon_nbt("axolotl", [5.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let dry = t.summon_nbt("axolotl", [5.5, -60.0, 9.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    run(&mut t, 5);
    let mut dead = false;
    for _ in 0..200 {
        for id in [a, dry] {
            let m = t.mobs.list.get_mut(&id).unwrap();
            m.health = 6.0;
            m.invulnerable = Default::default();
            t.hurt_mob(id, 1.0, DamageKind::PlayerAttack, Some(p));
        }
        run(&mut t, 1);
        assert!(!axolotl::playing_dead(&t.mobs.list[&dry]), "never on land");
        dead = axolotl::playing_dead(&t.mobs.list[&a]);
        if dead {
            break;
        }
    }
    assert!(dead);
    // (It learns who did it when it next looks, once a second.)
    assert!(until(&mut t, 21, |t| t.mobs.list[&a].effects.iter().any(|e| e.id == effect::REGENERATION)));
    run(&mut t, 150);
    let m = &t.mobs.list[&a];
    assert!(axolotl::playing_dead(m));
    assert!(m.health > 6.0, "it gets better: {}", m.health);
    // (It glides on with what push it had, as in vanilla, but steers nowhere.)
    assert!(!m.ai.mind.has(Mem::WalkTarget));
    assert!(m.zza < 0.05, "{}", m.zza);
    run(&mut t, 60);
    assert!(!axolotl::playing_dead(&t.mobs.list[&a]), "ten seconds");
}

#[test]
fn an_axolotl_dries_out_on_land() {
    let mut t = sim("axolotl-dry");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    let a = t.summon_nbt("axolotl", [2.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,Air:3s}")).unwrap();
    let fresh = t.summon_nbt("axolotl", [2.5, -60.0, 4.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    assert_eq!(t.mobs.list[&fresh].air, 6000);
    run(&mut t, 22);
    assert_eq!(t.mobs.list[&a].health, 14.0);
    run(&mut t, 2);
    assert_eq!(t.mobs.list[&a].health, 12.0);
    assert_eq!(t.mobs.list[&fresh].air, 6000 - 24);
    t.set_weather(0, 6000, true, false);
    for _ in 0..40 {
        t.tick_time();
    }
    run(&mut t, 2);
    assert_eq!(t.mobs.list[&fresh].air, 6000, "rain keeps it wet");
}

#[test]
fn axolotls_go_in_buckets_and_breed_for_buckets_of_fish() {
    let mut t = sim("axolotl-bucket");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [2.5, -60.0, 0.5]);
    let a = t.summon_nbt("axolotl", [3.5, -60.0, 0.5], &nbt("{Variant:4,Age:-500,Health:3.0f}")).unwrap();
    hold(&mut t, p, stack("water_bucket", 1));
    sounds(&mut rp);
    t.interact_mob(p, a, 0);
    assert!(gone(&t, a), "caught");
    t.mobs.list.retain(|_, m| !m.removed);
    assert!(sounds(&mut rp).contains(&"item.bucket.fill_axolotl"));
    let bucket = held(&t, p);
    assert_eq!(bucket.info().name, "axolotl_bucket");
    assert_eq!(bucket.component("axolotl/variant").and_then(|t| t.as_str()), Some("blue"));
    t.use_bucket(p, 0, Some(([5, -61, 0], 1)));
    let l = of_type(&t, ty::AXOLOTL);
    let m = &t.mobs.list[&l[0]];
    assert_eq!((l.len(), m.data.int(meta::AXOLOTL_VARIANT), m.baby_age, m.health), (1, 4, -500, 3.0));
    assert!(m.data.bool(meta::AXOLOTL_FROM_BUCKET));
    assert!((m.width() - 0.375).abs() < 1e-6, "a baby's own size: {}", m.width());

    // Two cyan ones, a bucket of fish each: the water stays, and so does the colour.
    let pair: Vec<i32> = (0..2).map(|i| t.summon_nbt("axolotl", [3.5, -60.0, 4.5 + i as f64], &nbt("{Variant:3,PersistenceRequired:1b}")).unwrap()).collect();
    place(&mut t, p, [2.5, -60.0, 4.5]);
    for &id in &pair {
        hold(&mut t, p, stack("tropical_fish_bucket", 1));
        t.interact_mob(p, id, 0);
        assert_eq!(held(&t, p).info().name, "water_bucket");
        assert!(t.mobs.list[&id].in_love > 0);
    }
    assert!(until(&mut t, 590, |t| of_type(t, ty::AXOLOTL).len() == 4), "a baby");
    let baby = *of_type(&t, ty::AXOLOTL).last().unwrap();
    let m = &t.mobs.list[&baby];
    assert!(m.is_baby() && m.persistent);
    assert!(matches!(m.data.int(meta::AXOLOTL_VARIANT), 3 | 4));
}

#[test]
fn axolotls_help_whoever_kills_what_they_fight() {
    let mut t = sim("axolotl-help");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [9.5, -59.0, 0.5]);
    tank(&mut t, 3);
    let a = t.summon_nbt("axolotl", [2.5, -59.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let d = t.summon_nbt("drowned", [6.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    assert!(until(&mut t, 1000, |t| t.mobs.list[&a].ai.mind.entity(Mem::AttackTarget) == Some(d)), "it goes for the drowned");
    t.add_effect(p, Effect::new(effect::MINING_FATIGUE, 6000, 2));
    t.hurt_mob(d, 100.0, DamageKind::PlayerAttack, Some(p));
    run(&mut t, 3);
    let has = |id| t.players[&p].effects.iter().find(|e| e.id == id).map(|e| e.duration);
    assert!(has(effect::REGENERATION).is_some_and(|d| (90..=100).contains(&d)), "{:?}", has(effect::REGENERATION));
    assert_eq!(has(effect::MINING_FATIGUE), None);
}

#[test]
fn an_axolotl_follows_a_bucket_of_fish() {
    let mut t = sim("axolotl-tempt");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [10.5, -60.0, 0.5]);
    tank(&mut t, 2);
    hold(&mut t, p, stack("tropical_fish_bucket", 1));
    let a = t.summon_nbt("axolotl", [2.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    assert!(until(&mut t, 600, |t| t.mobs.list[&a].dist_sqr([10.5, -60.0, 0.5]) < 7.0), "{:?}", t.mobs.list[&a].pos);
}

// ----- frogs and tadpoles -----

fn memory(t: &mut Sim, id: i32) -> &mut crate::game::mob::brain::Mind {
    &mut t.mobs.list.get_mut(&id).unwrap().ai.mind
}

#[test]
fn a_frog_eats_small_cubes_and_leaves_the_froglight_of_its_kind() {
    for (kind, light) in [("temperate", "ochre_froglight"), ("warm", "pearlescent_froglight"), ("cold", "verdant_froglight")] {
        let mut t = sim("frog-tongue");
        calm(&mut t);
        let (_p, mut rp) = join(&mut t, [14.5, -60.0, 0.5]);
        let f = t.summon_nbt("frog", [2.5, -60.0, 0.5], &nbt(&format!("{{variant:\"minecraft:{kind}\",PersistenceRequired:1b}}"))).unwrap();
        let big = t.summon_nbt("magma_cube", [0.5, -60.0, 6.5], &nbt("{Size:1,PersistenceRequired:1b,NoAI:1b}")).unwrap();
        let small = "{Size:0,PersistenceRequired:1b,NoAI:1b,active_effects:[{id:\"minecraft:oozing\",duration:-1}]}";
        let cube = t.summon_nbt("magma_cube", [5.5, -60.0, 0.5], &nbt(small)).unwrap();
        sounds(&mut rp);
        let mut pulled = false;
        let mut heard = Vec::new();
        let eaten = until(&mut t, 1200, |t| {
            heard.extend(sounds(&mut rp));
            let m = &t.mobs.list[&f];
            pulled |= m.pose() == pose::USING_TONGUE;
            gone(t, cube)
        });
        assert!(eaten, "{kind}");
        assert!(pulled);
        heard.extend(sounds(&mut rp));
        assert!(heard.contains(&"entity.frog.tongue") && heard.contains(&"entity.frog.eat"), "{heard:?}");
        run(&mut t, 1);
        assert!(!t.mobs.list.contains_key(&cube), "swallowed at once");
        let drops: Vec<&str> = t.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some(stack.info().name) } else { None }).collect();
        assert_eq!(drops, [light]);
        let slimes = t.mobs.list.values().filter(|m| m.t.name == "slime").count();
        assert_eq!(slimes, 2, "from its effect");
        run(&mut t, 200);
        assert!(!gone(&t, big), "too big a mouthful");
    }
}

#[test]
fn frogs_leap_up_ledges_and_croak() {
    let mut t = sim("frog-jump");
    calm(&mut t);
    let (_p, mut rp) = join(&mut t, [16.5, -60.0, 0.5]);
    let f = t.summon_nbt("frog", [2.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    // A ledge it cannot walk up to, in a pen that keeps it near the player.
    for x in -4..13 {
        for z in -5..6 {
            let height = if x == -4 || x == 12 || z == -5 || z == 5 { 12 } else if x > 4 { 2 } else { 0 };
            for y in 0..height {
                t.command_setblock([x, -60 + y, z], if height == 2 { "stone" } else { "glass" });
            }
        }
    }
    sounds(&mut rp);
    let (mut poses, mut heard, mut top) = (Vec::new(), Vec::new(), 0.0_f64);
    // It only leaps where it cannot walk, so that takes a while. (A croak that ends just as
    // it leaps makes it fly in its standing pose, in vanilla too: hence more than one leap.)
    let done = until(&mut t, 30000, |t| {
        heard.extend(sounds(&mut rp));
        let m = &t.mobs.list[&f];
        poses.push(m.pose());
        if m.pose() == pose::LONG_JUMPING {
            top = top.max(m.pos[1] + 60.0);
        }
        poses.contains(&pose::CROAKING) && top > 0.0 && m.on_ground
    });
    assert!(done, "at {:?}", t.mobs.list[&f].pos);
    assert!(heard.contains(&"entity.frog.long_jump") && heard.contains(&"entity.frog.step"));
    assert!(top > 1.0, "a long jump goes high: {top}");
    assert!(until(&mut t, 200, |t| memory(t, f).has(Mem::LongJumpCooldownTicks)), "then it rests");
}

/// They keep out of the water until they first look for a way: that makes water cost them
/// nothing for good (`AmphibiousNodeEvaluator.prepare`), and they stroll through it too.
#[test]
fn frogs_that_have_gone_anywhere_stroll_through_the_water() {
    use crate::game::mob::blocks::PathType;
    let mut t = sim("frog-stroll");
    calm(&mut t);
    let _ = join(&mut t, [16.5, -60.0, 0.5]);
    tank(&mut t, 4);
    let f = t.summon_nbt("frog", [5.5, -58.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let cost = |t: &Sim| t.mobs.list[&f].ai.malus(PathType::Water);
    assert_eq!(cost(&t), 4.0);
    assert!(until(&mut t, 2000, |t| cost(t) == 0.0), "it looked for a way");
    let goes_to_water = until(&mut t, 4000, |t| {
        // (Inside of the glass, below the surface.)
        let Some(Tracker::Block { pos: b, .. }) = memory(t, f).walk_target().map(|w| w.target) else { return false };
        (0..12).contains(&b[0]) && (-5..6).contains(&b[2]) && (-60..-56).contains(&b[1])
    });
    assert!(goes_to_water, "at {:?}", t.mobs.list[&f].pos);
}

#[test]
fn frogs_lay_spawn_that_hatches_into_tadpoles() {
    let mut t = sim("frog-spawn");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [2.5, -60.0, 0.5]);
    // A pond in the ground.
    for x in 5..9 {
        for z in -2..3 {
            t.command_setblock([x, -61, z], "water");
        }
    }
    let pair: Vec<i32> = (0..2).map(|i| t.summon_nbt("frog", [2.5, -60.0, 1.5 + i as f64], &nbt("{PersistenceRequired:1b}")).unwrap()).collect();
    for &id in &pair {
        hold(&mut t, p, stack("slime_ball", 1));
        let at = t.mobs.list[&id].pos;
        place(&mut t, p, [at[0] - 0.8, -60.0, at[2]]);
        t.interact_mob(p, id, 0);
        assert!(t.mobs.list[&id].in_love > 0);
    }
    place(&mut t, p, [-10.5, -60.0, 0.5]);
    let pregnant = |t: &mut Sim| pair.iter().find(|id| t.mobs.list[id].ai.mind.has(Mem::IsPregnant)).copied();
    assert!(until(&mut t, 600, |t| pregnant(t).is_some()), "one of them is pregnant");
    assert_eq!(of_type(&t, ty::FROG).len(), 2, "no baby");
    assert!(t.mobs.list[&pair[0]].baby_age > 5000);
    sounds(&mut rp);
    let spawn = |t: &Sim| {
        (3..11).flat_map(|x| (-4..5).map(move |z| [x, -60, z])).find(|q| registry().block_of(t.bs(*q)).name == "frogspawn")
    };
    assert!(until(&mut t, 6000, |t| spawn(t).is_some()), "frogspawn on the water");
    assert!(sounds(&mut rp).contains(&"entity.frog.lay_spawn"));
    assert!(pregnant(&mut t).is_none());
    let at = spawn(&t).unwrap();
    assert!(t.has_block_tick(at, kind_of(&t, at)), "it will hatch");
    let state = t.bs(at);
    place(&mut t, p, [0.5, -60.0, 0.5]);
    t.frogspawn_tick(state, at);
    let young = of_type(&t, ty::TADPOLE);
    assert!((2..=5).contains(&young.len()), "{}", young.len());
    assert!(young.iter().all(|id| t.mobs.list[id].persistent));
    assert_eq!(spawn(&t), None);
    assert!(sounds(&mut rp).contains(&"block.frogspawn.hatch"));
}

fn kind_of(t: &Sim, p: [i32; 3]) -> u16 {
    registry().block_index(t.bs(p))
}

#[test]
fn tadpoles_grow_into_frogs_and_go_in_buckets() {
    let mut t = sim("tadpole");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [2.5, -60.0, 0.5]);
    tank(&mut t, 2);
    let a = t.summon_nbt("tadpole", [5.5, -59.5, 0.5], &nbt("{Age:100,CustomName:\"Tad\"}")).unwrap();
    let age = |t: &Sim, id: i32| mob::kinds::tadpole::age(&t.mobs.list[&id]);
    assert_eq!(age(&t, a), 100);
    run(&mut t, 5);
    assert_eq!(age(&t, a), 105);
    // A slime ball: a tenth of what is left, in whole seconds.
    place(&mut t, p, [4.0, -59.5, 0.5]);
    hold(&mut t, p, stack("slime_ball", 2));
    t.interact_mob(p, a, 0);
    assert_eq!(age(&t, a), 105 + (23895 / 20) / 10 * 20);
    assert_eq!(held(&t, p).count, 1);
    // A golden dandelion keeps it young.
    hold(&mut t, p, stack("golden_dandelion", 1));
    t.interact_mob(p, a, 0);
    assert!(t.mobs.list[&a].data.bool(meta::TADPOLE_AGE_LOCKED));
    run(&mut t, 5);
    assert_eq!(age(&t, a), 0);
    hold(&mut t, p, stack("slime_ball", 1));
    t.interact_mob(p, a, 0);
    assert_eq!((held(&t, p).count, age(&t, a)), (1, 0), "it does not eat now");
    // The bucket keeps its age and the lock.
    t.mobs.list.get_mut(&a).unwrap().kind = mob::kinds::Kind::Tadpole(777);
    hold(&mut t, p, stack("water_bucket", 1));
    sounds(&mut rp);
    t.interact_mob(p, a, 0);
    assert!(sounds(&mut rp).contains(&"item.bucket.fill_tadpole"));
    t.mobs.list.retain(|_, m| !m.removed);
    assert_eq!(held(&t, p).info().name, "tadpole_bucket");
    t.use_bucket(p, 0, Some(([2, -61, 0], 1)));
    let b = of_type(&t, ty::TADPOLE)[0];
    assert!(t.mobs.list[&b].data.bool(meta::TADPOLE_AGE_LOCKED));
    assert_eq!(age(&t, b), 777);
    // Twenty minutes old it is a frog, of the kind of this biome, with its name.
    let c = t.summon_nbt("tadpole", [5.5, -59.5, 0.5], &nbt("{Age:23998,CustomName:\"Tad\"}")).unwrap();
    sounds(&mut rp);
    run(&mut t, 3);
    assert!(gone(&t, c));
    let f = of_type(&t, ty::FROG);
    assert_eq!(f.len(), 1);
    let m = &t.mobs.list[&f[0]];
    assert!(m.persistent && m.custom_name.is_some() && !m.is_baby());
    assert!(m.ai.mind.has(Mem::LongJumpCooldownTicks));
    assert!(sounds(&mut rp).contains(&"entity.tadpole.grow_up"));
}

#[test]
fn lily_pads_and_frogspawn_float_on_water_only() {
    let mut t = sim("lily-pads");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [2.5, -60.0, 0.5]);
    for x in 4..7 {
        t.command_setblock([x, -61, 0], "water");
    }
    let look = |t: &mut Sim, at: [f64; 3]| {
        let pl = t.players.get_mut(&p).unwrap();
        let e = pl.eye();
        let d = [at[0] - e[0], at[1] - e[1], at[2] - e[2]];
        pl.snap.pos.yaw = (-d[0].atan2(d[2])).to_degrees() as f32;
        pl.snap.pos.pitch = (-d[1].atan2(d[0].hypot(d[2]))).to_degrees() as f32;
    };
    for (item, x) in [("lily_pad", 4), ("frogspawn", 5)] {
        hold(&mut t, p, stack(item, 2));
        look(&mut t, [x as f64 + 0.5, -60.12, 0.5]);
        t.use_item(p, 0);
        assert_eq!(registry().block_of(t.bs([x, -60, 0])).name, item);
        assert_eq!(held(&t, p).count, 1);
        // Not on dry land.
        look(&mut t, [2.5, -60.0, 2.5]);
        t.use_item(p, 0);
        assert_eq!(held(&t, p).count, 1, "{item} on grass");
        // The water gone, so is what floated on it.
        t.command_setblock([x, -61, 0], "stone");
        assert!(crate::data::behavior::air(t.bs([x, -60, 0])), "{item}");
    }
}

#[test]
fn a_frog_falls_softly() {
    let mut t = sim("frog-fall");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    let f = t.summon_nbt("frog", [2.5, -52.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:0b}")).unwrap();
    let far = t.summon_nbt("frog", [2.5, -50.0, 4.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    run(&mut t, 60);
    assert_eq!(t.mobs.list[&f].health, 10.0, "eight blocks: five hearts less");
    assert_eq!(t.mobs.list[&far].health, 8.0, "ten blocks");
}

#[test]
fn a_falling_block_crushes_frogspawn() {
    let mut t = sim("frogspawn-crush");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.command_setblock([2, -61, 0], "water");
    t.command_setblock([2, -60, 0], "frogspawn");
    t.command_setblock([2, -55, 0], "sand");
    super::falling_tests::step(&mut t, 60);
    assert_ne!(registry().block_of(t.bs([2, -60, 0])).name, "frogspawn");
    assert!(of_type(&t, ty::TADPOLE).is_empty());
    // Without its water it goes too.
    t.command_setblock([5, -61, 0], "water");
    t.command_setblock([5, -60, 0], "frogspawn");
    assert_eq!(registry().block_of(t.bs([5, -60, 0])).name, "frogspawn");
    t.command_setblock([5, -61, 0], "stone");
    assert!(crate::data::behavior::air(t.bs([5, -60, 0])));
}
