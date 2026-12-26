//! Creepers (mob/kinds/creeper.rs) on the flat test world (players stand at y = -60).

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::kinds::creeper::{is_ignited, is_powered, swell, swell_dir};

fn night(s: &mut Sim) {
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    // No natural spawns: a creeper wandering in could blow the test's mobs up.
    s.rules.set("spawn_mobs", 0);
}

/// Mob ticks with the projectile (bolt) ticks after them, game time moving on.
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

fn items(s: &Sim, name: &str) -> usize {
    s.entities.values().filter(|e| matches!(&e.body, Body::Item { stack, .. } if stack.info().name == name)).count()
}

#[test]
fn creepers_swell_and_blow_up_next_to_players() {
    let mut t = sim("creeper-boom");
    night(&mut t);
    let (p, _rp) = join(&mut t, [2.5, -60.0, 0.5]);
    let c = t.summon("creeper", [0.5, -60.0, 0.5]).unwrap();
    assert_eq!(swell_dir(&t.mobs.list[&c]), -1, "idle creepers shrink (data default -1)");
    let mut swelled: Option<u32> = None;
    // (Where it stood last: it may stroll off before it has seen the player.)
    let mut stood = [0, -61, 0];
    for i in 0..200 {
        run(&mut t, 1);
        match t.mobs.list.get_mut(&c) {
            Some(m) => {
                stood = [m.pos[0].floor() as i32, -61, m.pos[2].floor() as i32];
                if swelled.is_none() && swell_dir(m) == 1 {
                    swelled = Some(i);
                }
            }
            None => break,
        }
    }
    swelled.expect("it started to swell");
    assert!(!t.mobs.list.contains_key(&c), "it blew up");
    assert!(t.players[&p].health < 20.0, "and hurt the player: {}", t.players[&p].health);
    assert_ne!(t.world.get_block(stood[0], stood[1], stood[2]), t.world.get_block(10, -61, 10), "and left a crater under it: {stood:?}");
}

#[test]
fn creepers_shrink_back_when_the_player_gets_away() {
    let mut t = sim("creeper-calm");
    night(&mut t);
    let (p, _rp) = join(&mut t, [2.5, -60.0, 0.5]);
    let c = t.summon("creeper", [0.5, -60.0, 0.5]).unwrap();
    // (It looks for somebody every now and then, by chance.)
    for _ in 0..400 {
        run(&mut t, 1);
        if swell(t.mobs.list.get_mut(&c).unwrap()) >= 10 {
            break;
        }
    }
    assert!(swell(t.mobs.list.get_mut(&c).unwrap()) >= 10);
    // The player steps 20 blocks away (and is no longer worth chasing in creative).
    let pl = t.players.get_mut(&p).unwrap();
    pl.gamemode = 1;
    pl.snap.pos.x = 22.5;
    run(&mut t, 40);
    let m = t.mobs.list.get_mut(&c).expect("still there");
    assert_eq!(swell_dir(m), -1);
    assert_eq!(swell(m), 0, "shrunk back");
}

#[test]
fn flint_and_steel_lights_a_creeper_for_good() {
    let mut t = sim("creeper-lit");
    let (p, _rp) = join(&mut t, [1.5, -60.0, 0.5]);
    let pl = t.players.get_mut(&p).unwrap();
    let sel = pl.inv.selected;
    pl.inv.set(sel, stack("flint_and_steel", 1));
    let c = t.summon("creeper", [0.5, -60.0, 0.5]).unwrap();
    t.interact_mob(p, c, 0);
    assert!(is_ignited(&t.mobs.list[&c]), "lit");
    assert_eq!(t.players[&p].inv.held().damage(), 1, "the flint and steel wore");
    run(&mut t, 29);
    assert!(t.mobs.list.contains_key(&c), "a 30 tick fuse");
    run(&mut t, 2);
    assert!(!t.mobs.list.contains_key(&c), "then the blast");
}

#[test]
fn lightning_charges_creepers() {
    let mut t = sim("creeper-charge");
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let c = t.summon("creeper", [0.5, -60.0, 0.5]).unwrap();
    t.strike_lightning([0.5, -60.0, 0.5], None, false);
    run(&mut t, 1);
    let m = &t.mobs.list[&c];
    assert!(is_powered(m), "charged");
    assert!(m.health < 20.0, "and still hurt by the bolt: {}", m.health);
    let saved = t.mob_nbt(c).unwrap();
    assert_eq!(saved.int("powered"), Some(1));
}

#[test]
fn charged_creepers_blow_one_head_off() {
    let mut t = sim("creeper-heads");
    night(&mut t);
    t.rules.set("mob_griefing", 0);
    let (p, _rp) = join(&mut t, [12.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let c = t.summon_nbt("creeper", [0.5, -60.0, 0.5], &nbt("{powered:1b,ignited:1b}")).unwrap();
    let mut zombies = Vec::new();
    for x in [1.5, -0.5] {
        let z = t.summon("zombie", [x, -60.0, 0.5]).unwrap();
        t.mobs.list.get_mut(&z).unwrap().health = 1.0;
        zombies.push(z);
    }
    run(&mut t, 32);
    assert!(!t.mobs.list.contains_key(&c));
    assert!(zombies.iter().all(|z| t.mobs.list.get(z).is_none_or(|m| m.dead)), "both zombies died");
    assert_eq!(items(&t, "zombie_head"), 1, "one head per creeper");
}

#[test]
fn skeletons_shooting_creepers_win_music_discs() {
    let mut t = sim("creeper-disc");
    night(&mut t);
    let (p, _rp) = join(&mut t, [12.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let sk = t.summon("skeleton", [6.5, -60.0, 0.5]).unwrap();
    let c = t.summon("creeper", [0.5, -60.0, 0.5]).unwrap();
    t.hurt_mob(c, 100.0, DamageKind::Arrow, Some(sk));
    let discs = t.entities.values().filter(|e| matches!(&e.body, Body::Item { stack, .. } if stack.info().name.starts_with("music_disc"))).count();
    assert_eq!(discs, 1, "a music disc");
}

#[test]
fn creepers_swell_from_falls() {
    let mut t = sim("creeper-fall");
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let c = t.summon("creeper", [0.5, -50.0, 0.5]).unwrap();
    let mut landed = None;
    for _ in 0..60 {
        run(&mut t, 1);
        let m = t.mobs.list.get_mut(&c).unwrap();
        if m.on_ground {
            landed = Some(swell(m));
            break;
        }
    }
    // A 10 block fall adds (int)(10 * 1.5) after that tick's shrink step (float error in
    // the fall distance can make it 14).
    assert!(matches!(landed, Some(14 | 15)), "swell at landing {landed:?}");
    run(&mut t, 20);
    assert!(t.mobs.list.contains_key(&c), "no blast from a fall alone");
}

#[test]
fn creepers_save_their_fuse() {
    let mut t = sim("creeper-save");
    let (p, _rp) = join(&mut t, [8.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let c = t.summon_nbt("creeper", [0.5, -60.0, 0.5], &nbt("{Fuse:60s,ExplosionRadius:5b}")).unwrap();
    let saved = t.mob_nbt(c).unwrap();
    assert_eq!(saved.int("Fuse"), Some(60));
    assert_eq!(saved.int("ExplosionRadius"), Some(5));
    assert_eq!(saved.int("powered"), Some(0));
    assert_eq!(saved.int("ignited"), Some(0));
}

#[test]
fn a_blast_on_the_ground_reaches_everything_in_sight() {
    // A creeper explodes at its feet, right on top of the ground: sight lines that end
    // there are clear (vanilla's clip does not count a touch at the far end), so the blast
    // does its full harm. Two blocks away that is 24, enough for a healthy zombie.
    let mut t = sim("creeper-reach");
    night(&mut t);
    t.rules.set("mob_griefing", 0);
    let (p, _rp) = join(&mut t, [12.5, -60.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let c = t.summon_nbt("creeper", [0.5, -60.0, 0.5], &nbt("{ignited:1b}")).unwrap();
    let z = t.summon_nbt("zombie", [2.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    // A rider sits above the ground, so every line to it comes down to the blast.
    let chicken = t.summon_nbt("chicken", [-1.5, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    let rider = t.summon_nbt("zombie", [-1.5, -60.0, 0.5], &nbt("{NoAI:1b,IsBaby:1b}")).unwrap();
    assert!(t.start_riding(rider, chicken, true));
    run(&mut t, 32);
    assert!(!t.mobs.list.contains_key(&c), "it blew up");
    for (id, what) in [(z, "the zombie"), (rider, "the rider"), (chicken, "the chicken")] {
        assert!(t.mobs.list.get(&id).is_none_or(|m| m.dead), "{what} died: {:?}", t.mobs.list.get(&id).map(|m| m.health));
    }
}
