//! Furnaces and campfires that sleep while they only count, beside others that have a turn in every tick.

use super::interact_tests::tick_block_entities;
use super::redstone_tests::{TestSim, sim, state_string};
use super::update::*;
use super::*;
use crate::game::machine::Machine;
use crate::game::mob::Rng;

fn cmd(s: &mut Sim, c: &str) -> String {
    s.console_command(c, false).join("\n")
}

/// What there is to see of a furnace: its block, what it would be saved as, and the numbers a screen
/// shows.
fn looks(s: &Sim, p: P) -> String {
    let data = s.containers.machine_now(&p).map(|m| m.data());
    format!("{} {:?} {data:?}", state_string(s.bs(p)), s.block_entity_view(p))
}

/// Furnaces with hoppers over, under and beside them, whose things are changed by chance, some of them
/// broken and built again: nobody can tell that they sleep.
#[test]
fn furnaces_that_sleep_count_like_those_awake() {
    const ROW: i32 = 16;
    let (mut slept, mut turns) = (0, 0);
    for seed in 0..12u32 {
        let mut both: [TestSim; 2] = ["furnaces_asleep", "furnaces_awake"].map(|n| sim(&format!("{n}_{seed}")));
        both[1].tickers.nobody_sleeps = true;
        let mut r = Rng::seeded(seed as i64 as _);
        let at = |i: i32| [i * 2 - ROW, -58, 0];
        let build = |both: &mut [TestSim; 2], r: &mut Rng, p: P| {
            let kind = ["furnace", "blast_furnace", "smoker"][r.int(3) as usize];
            let fire = ["", "", r#"{Items:[{Slot:0b,id:"minecraft:beef",count:20},{Slot:1b,id:"minecraft:coal",count:5}]}"#][r.int(3) as usize];
            both.iter_mut().for_each(|s| s.command_setblock(p, &format!("{kind}{fire}")));
        };
        for i in 0..ROW {
            let [x, y, z] = at(i);
            build(&mut both, &mut r, [x, y, z]);
            for (place, hopper) in [([x, y + 1, z], "hopper[facing=down]"), ([x, y - 1, z], "hopper[facing=down]"), ([x, y, z + 1], "hopper[facing=north]")] {
                if r.int(2) == 0 {
                    both.iter_mut().for_each(|s| s.command_setblock(place, hopper));
                }
            }
        }
        for tick in 0..1500 {
            for _ in 0..r.int(12) / 10 {
                let p = at(r.int(ROW));
                match r.int(30) {
                    0 => build(&mut both, &mut r, p),
                    1 => both.iter_mut().for_each(|s| s.command_setblock(p, "air")),
                    2 => both.iter_mut().for_each(|s| s.store_machines()),
                    // Others come and go, and all have other places in the order.
                    3 => {
                        for s in &mut both {
                            let mut list = s.tickers.to_vec();
                            list.reverse();
                            s.tickers.set(list);
                            let s = &mut **s;
                            s.containers.in_order(&s.tickers);
                        }
                    }
                    n => {
                        let (what, slot) = match n % 3 {
                            0 => (["raw_iron", "beef", "cobblestone", "dirt", "air", "raw_iron"][r.int(6) as usize], 0),
                            1 => (["coal", "stick", "oak_slab", "coal", "lava_bucket", "air"][r.int(6) as usize], 1),
                            _ => (["iron_ingot", "cooked_beef", "air", "air"][r.int(4) as usize], 2),
                        };
                        let stack = if what == "air" { ItemStack::EMPTY } else { ItemStack::new(crate::data::items::item_id(what).unwrap(), 1 + r.int(if slot == 2 { 64 } else { 5 }) as u8) };
                        // Into the furnace, or into a hopper that brings it there.
                        let to = match (slot, r.int(2)) {
                            (0, 1) => ([p[0], p[1] + 1, p[2]], r.int(5) as usize),
                            (1, 1) => ([p[0], p[1], p[2] + 1], r.int(5) as usize),
                            _ => (p, slot),
                        };
                        for s in &mut both {
                            _ = s.fill_slot(to.0, to.1, stack.clone());
                        }
                    }
                }
            }
            both.iter_mut().for_each(|s| tick_block_entities(s));
            for i in 0..ROW {
                let asleep = both[0].containers.get(&at(i)).is_some_and(|c| matches!(&c.machine, Some(Machine::Furnace(f)) if f.asleep.is_some()));
                slept += asleep as u32;
                turns += 1;
                if asleep && r.int(8) == 0 || tick % 50 == 0 {
                    assert_eq!(looks(&both[0], at(i)), looks(&both[1], at(i)), "seed {seed} tick {tick} furnace {i}");
                }
            }
        }
        for i in 0..ROW {
            let [a, b] = [0, 1].map(|k| both[k].block_entity_data(at(i)));
            assert_eq!(a, b, "seed {seed} at the end, furnace {i}");
        }
    }
    assert!(slept * 6 > turns, "they hardly sleep: {slept} of {turns}");
}

/// The same for campfires, lit, out, or drowned.
#[test]
fn campfires_that_sleep_cook_like_those_awake() {
    const ROW: i32 = 16;
    let (mut slept, mut turns, mut cooked) = (0, 0, 0);
    for seed in 0..24u32 {
        let mut both: [TestSim; 2] = ["campfires_asleep", "campfires_awake"].map(|n| sim(&format!("{n}_{seed}")));
        both[1].tickers.nobody_sleeps = true;
        let mut r = Rng::seeded(seed as i64 as _);
        let at = |i: i32| [i * 2 - ROW, -58, 0];
        let build = |both: &mut [TestSim; 2], r: &mut Rng, p: P| {
            let kind = ["campfire", "soul_campfire", "campfire[lit=false]"][r.int(3) as usize];
            // (Data can say anything: cooked further than there is to cook, less than nothing.)
            let food = [
                "",
                "",
                r#"{Items:[{Slot:0b,id:"minecraft:beef",count:1},{Slot:2b,id:"minecraft:cod",count:1}],CookingTotalTimes:[I;600,0,90,0],CookingTimes:[I;590,7,0,0]}"#,
                r#"{Items:[{Slot:1b,id:"minecraft:potato",count:1}],CookingTotalTimes:[I;10,40,-3,100],CookingTimes:[I;50,-20,30,33]}"#,
            ][r.int(4) as usize];
            both.iter_mut().for_each(|s| _ = cmd(s, &format!("setblock {} {} {} {kind}{food}", p[0], p[1], p[2])));
        };
        for i in 0..ROW {
            build(&mut both, &mut r, at(i));
        }
        for tick in 0..1500 {
            if r.int(8) == 0 {
                let p = at(r.int(ROW));
                let lit = |s: &Sim| registry().prop(s.bs(p), "lit").map(|l| l == "true");
                match r.int(24) {
                    0 => build(&mut both, &mut r, p),
                    1 => both.iter_mut().for_each(|s| s.command_setblock(p, "air")),
                    2 => both.iter_mut().for_each(|s| s.store_machines()),
                    3 => {
                        for s in &mut both {
                            let mut list = s.tickers.to_vec();
                            list.reverse();
                            s.tickers.set(list);
                            let s = &mut **s;
                            s.containers.in_order(&s.tickers);
                        }
                    }
                    4..8 => {
                        if let Some(l) = lit(&both[0]) {
                            for s in &mut both {
                                let state = registry().with_prop(s.bs(p), "lit", if l { "false" } else { "true" });
                                s.set_block(p[0], p[1], p[2], state, true);
                            }
                        }
                    }
                    20 => both.iter_mut().for_each(|s| _ = cmd(s, &format!("data merge block {} {} {} {{CookingTimes:[I;9,80,-4,570]}}", p[0], p[1], p[2]))),
                    8 => {
                        let place = r.int(4) as usize;
                        both.iter_mut().for_each(|s| _ = s.campfire_set(p, place, ItemStack::EMPTY));
                    }
                    _ => {
                        let food = ItemStack::new(crate::data::items::item_id(["beef", "cod", "kelp"][r.int(3) as usize]).unwrap(), 1);
                        let [a, b] = both.each_mut().map(|s| s.campfire_place_food(None, p, &food));
                        assert_eq!(a, b);
                    }
                }
            }
            both.iter_mut().for_each(|s| tick_block_entities(s));
            for i in 0..ROW {
                let asleep = both[0].containers.get(&at(i)).is_some_and(|c| matches!(&c.machine, Some(Machine::Campfire(f)) if f.asleep.is_some()));
                slept += asleep as u32;
                turns += 1;
                if asleep && r.int(8) == 0 || tick % 50 == 0 {
                    assert_eq!(looks(&both[0], at(i)), looks(&both[1], at(i)), "seed {seed} tick {tick} campfire {i}");
                }
            }
            let [a, b] = both.each_mut().map(|s| s.entities.len());
            assert_eq!(a, b, "seed {seed} tick {tick}: what fell off when it was done");
        }
        cooked += both[0].entities.len();
        for i in 0..ROW {
            let [a, b] = [0, 1].map(|k| both[k].block_entity_data(at(i)));
            assert_eq!(a, b, "seed {seed} at the end, campfire {i}");
        }
    }
    assert!(slept * 6 > turns && cooked > 200, "{slept} of {turns} turns slept, {cooked} cooked");
}

/// A lit campfire is heard once in 50 turns, asleep or not.
#[test]
fn campfires_that_sleep_crackle_as_often() {
    let heard = [false, true].map(|awake| {
        let mut s = sim(if awake { "crackle_awake" } else { "crackle_asleep" });
        s.tickers.nobody_sleeps = awake;
        let (_, mut rx) = super::environment_tests::join(&mut s, [0.5, -58.0, 2.5]);
        for x in 0..10 {
            s.command_setblock([x, -58, 0], "campfire");
        }
        let mut heard = 0;
        for _ in 0..5000 {
            tick_block_entities(&mut s);
            heard += std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(&**e, Event::LevelSound { name: "block.campfire.crackle", .. })).count();
        }
        heard
    });
    // (1,000 of 50,000 turns, give or take 31.)
    assert!(heard.iter().all(|h| (850..1150).contains(h)), "{heard:?}");
}

/// What somebody who looks into a burning furnace is told: a number a tick, though it sleeps.
#[test]
fn a_screen_shows_a_sleeping_furnace_count() {
    let at = [2, -60, 0];
    let mut s = sim("furnace_screen_asleep");
    s.command_setblock(at, "furnace");
    tick_block_entities(&mut s);
    for (slot, what) in [(0, "raw_iron"), (1, "coal")] {
        s.fill_slot(at, slot, ItemStack::new(crate::data::items::item_id(what).unwrap(), 9)).unwrap();
    }
    let data = |s: &Sim| s.containers.machine_now(&at).unwrap().data();
    tick_block_entities(&mut s);
    assert_eq!(data(&s)[..4], [1600, 1600, 1, 200]);
    let mut turns = 0;
    for t in 1..=400 {
        let last = s.containers.get(&at).unwrap().machine.clone().unwrap().data();
        tick_block_entities(&mut s);
        turns += (s.containers.get(&at).unwrap().machine.as_ref().unwrap().data() != last) as i32;
        assert_eq!(data(&s)[..4], [1600 - t, 1600, (t + 1) % 200, 200]);
    }
    // (One in four when there are hardly any machines: see `SWEEP`.)
    assert!(turns < 120, "{turns} turns in 400 ticks");
}
