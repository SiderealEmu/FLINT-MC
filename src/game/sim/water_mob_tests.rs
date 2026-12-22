//! Water mobs and bats (mob/kinds/fish.rs, squid.rs, dolphin.rs, guardian.rs, bat.rs,
//! sim/water_mobs.rs) on the flat test world (players stand at y = -60 on grass).

use super::environment_tests::join;
use super::redstone_tests::{sim, st, stack};
use super::*;
use crate::game::effect;
use crate::game::mob::kinds::{bat, dolphin, fish, guardian};
use crate::game::mob::slot;
use crate::game::mob::types_gen::{id as ty, meta};

pub(super) fn calm(s: &mut Sim) {
    s.rules.set("spawn_mobs", 0);
}

pub(super) fn run(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let g = s.world.game_time() + 1;
        s.world.set_game_time(g);
        s.tick += 1;
        s.tick_mobs();
        s.tick_entities();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

pub(super) fn nbt(s: &str) -> crate::nbt::Compound {
    crate::command::snbt::parse_str(s).ok().unwrap().as_compound().unwrap().clone()
}

pub(super) fn hold(t: &mut Sim, p: i32, s: ItemStack) {
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.set(sel, s);
}

pub(super) fn held(t: &Sim, p: i32) -> ItemStack {
    t.players[&p].inv.held().clone()
}

/// A glass tank of water on the grass, from x 0 to 11, y -60 to -60 + `deep` - 1, z -5 to 5.
pub(super) fn tank(t: &mut Sim, deep: i32) {
    let (water, glass) = (st("water", &[("level", "0")]), st("glass", &[]));
    for x in -1..=12 {
        for z in -6..=6 {
            let wall = x == -1 || x == 12 || z == -6 || z == 6;
            // The walls go higher than a dolphin leaps.
            for y in 0..if wall { deep + 5 } else { deep } {
                t.set_block(x, -60 + y, z, if wall { glass } else { water }, false);
            }
        }
    }
}

pub(super) fn of_type(t: &Sim, ty: u16) -> Vec<i32> {
    let mut l: Vec<i32> = t.mobs.list.values().filter(|m| m.ty == ty && !m.dead && !m.removed).map(|m| m.id).collect();
    l.sort_unstable();
    l
}

/// What Java clients heard since the last call.
pub(super) fn sounds(rp: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<&'static str> {
    let mut out = Vec::new();
    while let Ok(e) = rp.try_recv() {
        match &*e {
            Event::MobSound { java, .. } | Event::Sound { java, .. } => out.push(*java),
            _ => {}
        }
    }
    out
}

#[test]
fn fish_swim_in_water_and_choke_on_land() {
    let mut t = sim("fish-swim");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    tank(&mut t, 4);
    let swimmer = t.summon_nbt("cod", [5.5, -58.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let stranded = t.summon_nbt("cod", [5.5, -60.0, 9.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let (mut way, mut last, mut gone_at) = (0.0, t.mobs.list[&swimmer].pos, None);
    for tick in 0..2000 {
        run(&mut t, 1);
        let m = &t.mobs.list[&swimmer];
        // Now and then one bobs above the surface for a moment.
        assert!(m.pos[1] < -55.0 && m.air > 280, "it stays in: {:?} at {tick}", m.pos);
        way += m.dist_sqr(last).sqrt();
        last = m.pos;
        if gone_at.is_none() && t.mobs.list.get(&stranded).is_none_or(|m| m.dead) {
            gone_at = Some(tick);
        }
        if way > 5.0 && gone_at.is_some() {
            break;
        }
    }
    assert!(way > 5.0, "it swims about: {way}");
    // 300 ticks of air, 20 to the first 2 damage, 20 more to the second (3 health).
    let gone_at = gone_at.expect("choked");
    assert!((330..=345).contains(&gone_at), "{gone_at}");
}

#[test]
fn fish_of_a_kind_swim_in_schools() {
    let mut t = sim("fish-school");
    calm(&mut t);
    let (_p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    tank(&mut t, 4);
    for i in 0..5 {
        t.summon_nbt("cod", [3.5 + i as f64, -58.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    }
    t.summon_nbt("pufferfish", [5.5, -58.0, 2.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    for _ in 0..3000 {
        run(&mut t, 1);
        let cods = of_type(&t, ty::COD);
        // One school, or two that never join: a leader follows nobody.
        let states: Vec<fish::State> = cods.iter().map(|i| fish::state(&t.mobs.list[i])).collect();
        if states.iter().all(|s| s.leader.is_some() || s.school > 1) {
            assert!(states.iter().any(|s| s.leader.is_none()), "someone leads");
            for s in &states {
                assert!(s.leader.is_none_or(|l| cods.contains(&l)), "they follow their own kind");
            }
            return;
        }
    }
    panic!("no school");
}

#[test]
fn a_bucket_keeps_the_fish_as_it_was() {
    let mut t = sim("fish-bucket");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [2.5, -60.0, 0.5]);
    // Kob, blue on orange: small (0) with pattern 0, body 1, marks 11.
    let look = 1 << 16 | 11 << 24;
    let f = t.summon_nbt("tropical_fish", [3.5, -60.0, 0.5], &nbt(&format!("{{Variant:{look},Health:2.0f,CustomName:\"Nemo\"}}"))).unwrap();
    assert_eq!(t.mobs.list[&f].data.int(meta::TROPICAL_FISH_ID_TYPE_VARIANT), look);
    hold(&mut t, p, stack("water_bucket", 1));
    sounds(&mut rp);
    t.interact_mob(p, f, 0);
    assert!(t.mobs.list.get(&f).is_none_or(|m| m.removed), "caught");
    t.mobs.list.retain(|_, m| !m.removed);
    assert!(sounds(&mut rp).contains(&"item.bucket.fill_fish"));
    let bucket = held(&t, p);
    assert_eq!(bucket.info().name, "tropical_fish_bucket");
    let text = |n: &str| bucket.component(n).and_then(|t| t.as_str()).map(|s| s.to_string());
    assert_eq!(text("tropical_fish/pattern").as_deref(), Some("kob"));
    assert_eq!(text("tropical_fish/base_color").as_deref(), Some("orange"));
    assert_eq!(text("tropical_fish/pattern_color").as_deref(), Some("blue"));
    // Out again, on the grass in front.
    t.use_bucket(p, 0, Some(([5, -61, 0], 1)));
    assert_eq!(held(&t, p).info().name, "bucket");
    assert_eq!(t.bs([5, -60, 0]), st("water", &[("level", "0")]));
    let heard = sounds(&mut rp);
    assert!(!heard.contains(&"item.bucket.empty"), "{heard:?}");
    let all = of_type(&t, ty::TROPICAL_FISH);
    assert_eq!(all.len(), 1);
    let m = &t.mobs.list[&all[0]];
    assert_eq!(m.data.int(meta::TROPICAL_FISH_ID_TYPE_VARIANT), look);
    assert_eq!(m.health, 2.0);
    assert!(m.custom_name.is_some());
    assert!(fish::from_bucket(m), "it never despawns");
    assert_eq!([m.pos[0], m.pos[2]], [5.5, 0.5]);
}

#[test]
fn mob_buckets_survive_the_wire() {
    let mut b = stack("salmon_bucket", 1);
    b.set_component("salmon/size", crate::nbt::Tag::String("large".into()));
    b.set_component("bucket_entity_data", crate::nbt::Tag::Compound(nbt("{Health:3.0f}")));
    let mut out = Vec::new();
    b.write_java(&mut out);
    let mut r = crate::net::buf::Reader::new(&out);
    let back = ItemStack::read_java(&mut r).unwrap();
    assert_eq!(back.component("salmon/size").and_then(|t| t.as_str()), Some("large"));
    assert!(back.component("bucket_entity_data").is_some());
}

#[test]
fn a_pufferfish_blows_up_and_stings() {
    let mut t = sim("puffer");
    calm(&mut t);
    tank(&mut t, 2);
    let f = t.summon_nbt("pufferfish", [5.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let (p, mut rp) = join(&mut t, [9.5, -60.0, 0.5]);
    run(&mut t, 5);
    assert_eq!(fish::puff_state(&t.mobs.list[&f]), 0);
    let at = t.mobs.list[&f].pos;
    let mut poisoned = false;
    for _ in 0..400 {
        // Stay with it.
        let at = t.mobs.list.get(&f).map_or(at, |m| m.pos);
        t.players.get_mut(&p).unwrap().snap.pos.x = at[0] + 0.3;
        t.players.get_mut(&p).unwrap().snap.pos.y = at[1];
        t.players.get_mut(&p).unwrap().snap.pos.z = at[2];
        run(&mut t, 1);
        let pl = &t.players[&p];
        poisoned = pl.effects.iter().any(|e| e.id == effect::POISON);
        if poisoned {
            break;
        }
    }
    assert!(poisoned);
    assert!(fish::puff_state(&t.mobs.list[&f]) > 0);
    assert!(t.players[&p].health < 20.0);
    let mut stung = false;
    while let Ok(e) = rp.try_recv() {
        stung |= matches!(&*e, Event::GameEvent { event: 9, .. });
    }
    assert!(stung, "only the stung player hears it");
}

#[test]
fn a_dolphin_breathes_dries_out_and_takes_fish() {
    let mut t = sim("dolphin");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [14.5, -60.0, 0.5]);
    tank(&mut t, 4);
    let d = t.summon_nbt("dolphin", [5.5, -59.0, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    assert_eq!(t.mobs.list[&d].air, 4800);
    t.mobs.list.get_mut(&d).unwrap().air = 200;
    let mut up = false;
    for _ in 0..200 {
        run(&mut t, 1);
        up |= t.mobs.list[&d].air == 4800;
        if up {
            break;
        }
    }
    assert!(up, "it came up for air: {:?} {}", t.mobs.list[&d].pos, t.mobs.list[&d].air);
    // On land it dries out.
    let dry = t.summon_nbt("dolphin", [5.5, -60.0, 9.5], &nbt("{PersistenceRequired:1b,Moistness:20}")).unwrap();
    run(&mut t, 19);
    assert_eq!(t.mobs.list[&dry].health, 10.0);
    run(&mut t, 2);
    assert_eq!(t.mobs.list[&dry].health, 9.0);
    // A fish, and nowhere to lead: it forgets about it.
    let at = t.mobs.list[&d].pos;
    let pl = t.players.get_mut(&p).unwrap();
    (pl.snap.pos.x, pl.snap.pos.y, pl.snap.pos.z) = (at[0], at[1], at[2] + 1.0);
    hold(&mut t, p, stack("cod", 2));
    t.interact_mob(p, d, 0);
    assert_eq!(held(&t, p).count, 1);
    assert!(t.mobs.list[&d].data.bool(meta::DOLPHIN_GOT_FISH));
    // (It finishes a leap first.)
    for _ in 0..1000 {
        run(&mut t, 1);
        if !t.mobs.list[&d].data.bool(meta::DOLPHIN_GOT_FISH) {
            break;
        }
    }
    assert!(!t.mobs.list[&d].data.bool(meta::DOLPHIN_GOT_FISH));
    // One that knows of a wreck far to the north leads the way (up to the glass here).
    dolphin::treasure_found(t.mobs.list.get_mut(&d).unwrap(), Some([5, -60, -200]));
    let mut north = false;
    for _ in 0..2000 {
        // Fed again should it get stuck, which makes it give up.
        t.mobs.list.get_mut(&d).unwrap().data.set_bool(meta::DOLPHIN_GOT_FISH, true);
        run(&mut t, 1);
        north |= t.mobs.list[&d].pos[2] < -4.0;
        if north {
            break;
        }
    }
    assert!(north, "{:?}", t.mobs.list[&d].pos);
}

#[test]
fn dolphins_play_with_items_and_swim_with_players() {
    let mut t = sim("dolphin-play");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [14.5, -60.0, 0.5]);
    tank(&mut t, 4);
    let d = t.summon_nbt("dolphin", [5.5, -59.0, 0.5], &nbt("{PersistenceRequired:1b,CanPickUpLoot:1b}")).unwrap();
    // Out of reach of the items, in earshot of the dolphin.
    let at = &mut t.players.get_mut(&p).unwrap().snap.pos;
    (at.x, at.y) = (5.5, -47.0);
    for (i, item) in ["kelp", "cod", "stick", "bone"].iter().enumerate() {
        t.spawn_entity([2.5 + i as f64 * 2.0, -58.5, 0.5], [0.0; 3], Body::Item { stack: stack(item, 1), pickup_delay: 0 });
    }
    let (mut took, mut tossed, mut heard) = (false, false, false);
    for i in 0..20_000 {
        run(&mut t, 1);
        // It calls only when it sets out for an item, so there is always a new one.
        if i % 500 == 499 {
            t.spawn_entity([4.5, -58.5, 0.5], [0.0; 3], Body::Item { stack: stack("kelp", 1), pickup_delay: 0 });
        }
        let holds = !t.mobs.list[&d].equipment[slot::MAINHAND].is_empty();
        took |= holds;
        tossed |= took && !holds;
        heard |= sounds(&mut rp).contains(&"entity.dolphin.play");
        let m = t.mobs.list.get_mut(&d).unwrap();
        if !m.in_water() && m.pos[1] < -59.0 {
            // It leapt out of the tank.
            m.pos = [5.5, -59.0, 0.5];
        }
        if tossed && heard {
            break;
        }
    }
    let m = &t.mobs.list[&d];
    let state = (m.pos, m.vel, m.pitch, m.on_ground, m.in_water(), m.air, m.ai.goals.running_names());
    assert!(took && tossed && heard, "took {took}, tossed {tossed}, heard {heard}: {state:?}");
    let mut graced = false;
    for _ in 0..600 {
        let at = t.mobs.list[&d].pos;
        let pl = t.players.get_mut(&p).unwrap();
        (pl.snap.pos.x, pl.snap.pos.y, pl.snap.pos.z) = (at[0] + 2.0, at[1], at[2]);
        pl.stance.swimming = true;
        run(&mut t, 1);
        graced = t.players[&p].effects.iter().any(|e| e.id == effect::DOLPHINS_GRACE);
        if graced {
            break;
        }
    }
    assert!(graced);
}

#[test]
fn a_guardian_burns_players_with_its_beam_and_pricks_attackers() {
    let mut t = sim("guardian");
    calm(&mut t);
    // In the water with it: sight ends at glass.
    let (p, _rp) = join(&mut t, [10.5, -58.5, 0.5]);
    tank(&mut t, 4);
    let g = t.summon_nbt("guardian", [5.5, -58.5, 0.5], &nbt("{PersistenceRequired:1b}")).unwrap();
    let (mut locked_at, mut hit_at) = (None, None);
    for tick in 0..2000 {
        t.players.get_mut(&p).unwrap().health = 20.0;
        run(&mut t, 1);
        if guardian::beam_target(&t.mobs.list[&g]) == p {
            locked_at.get_or_insert(tick);
        } else if hit_at.is_none() {
            locked_at = locked_at.filter(|_| t.players[&p].health < 20.0);
        }
        if t.players[&p].health < 20.0 {
            hit_at = Some(tick);
            break;
        }
    }
    let (locked, hit) = (locked_at.expect("locked on"), hit_at.expect("hit"));
    assert_eq!(hit - locked, 80, "four seconds of beam");
    // Struck while it rests it pricks back.
    let mut pricked = false;
    for _ in 0..2000 {
        if guardian::is_moving(&t.mobs.list[&g]) {
            run(&mut t, 1);
            continue;
        }
        t.players.get_mut(&p).unwrap().health = 20.0;
        t.players.get_mut(&p).unwrap().invulnerable = 0;
        t.hurt_mob(g, 1.0, DamageKind::PlayerAttack, Some(p));
        pricked = t.players[&p].health < 20.0;
        break;
    }
    assert!(pricked);
}

#[test]
fn an_elder_guardian_tires_players_out() {
    let mut t = sim("elder");
    calm(&mut t);
    let (p, mut rp) = join(&mut t, [14.5, -60.0, 0.5]);
    tank(&mut t, 4);
    let g = t.summon_nbt("elder_guardian", [5.5, -59.5, 0.5], &nbt("{}")).unwrap();
    assert!(t.mobs.list[&g].persistent);
    assert_eq!(t.mobs.list[&g].max_health(), 80.0);
    run(&mut t, 1201);
    let e = t.players[&p].effects.iter().find(|e| e.id == effect::MINING_FATIGUE).cloned().expect("tired");
    assert_eq!(e.amplifier, 2);
    assert_eq!(t.mobs.list[&g].home.map(|h| h.1), Some(16));
    let mut seen = false;
    while let Ok(e) = rp.try_recv() {
        seen |= matches!(&*e, Event::GameEvent { event: 10, .. });
    }
    assert!(seen, "its face");
}

#[test]
fn bats_hang_until_someone_comes_near() {
    let mut t = sim("bat");
    calm(&mut t);
    let (p, _rp) = join(&mut t, [20.5, -60.0, 0.5]);
    let stone = st("stone", &[]);
    for x in -4..=4 {
        for z in -4..=4 {
            t.set_block(x, -56, z, stone, false);
        }
    }
    // Under a block, at rest (BatFlags 1).
    let b = t.summon_nbt("bat", [0.5, -56.9, 0.5], &nbt("{BatFlags:1b,PersistenceRequired:1b}")).unwrap();
    run(&mut t, 40);
    let m = &t.mobs.list[&b];
    assert!(bat::is_resting(m));
    assert_eq!(m.vel, [0.0; 3]);
    t.players.get_mut(&p).unwrap().snap.pos.x = 2.5;
    t.players.get_mut(&p).unwrap().snap.pos.y = -58.0;
    // (One in a hundred lands again at once.)
    let mut flew = false;
    for _ in 0..200 {
        run(&mut t, 1);
        flew |= !bat::is_resting(&t.mobs.list[&b]);
        if flew {
            break;
        }
    }
    assert!(flew, "off it flies");
    let from = t.mobs.list[&b].pos;
    let mut far = 0.0_f64;
    for _ in 0..400 {
        run(&mut t, 1);
        far = far.max(t.mobs.list[&b].dist_sqr(from));
        if far > 0.5 {
            break;
        }
    }
    assert!(far > 0.5, "it flutters about: {far}");
}
