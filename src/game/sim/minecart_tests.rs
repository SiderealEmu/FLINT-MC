//! Minecarts of every kind (mob/vehicle/minecart.rs, sim/minecarts.rs) and hoppers reaching
//! vehicle chests (sim/hopper.rs). The exact numbers come from a vanilla 26.4.1 server
//! (tools/parity/entities/carts*.txt, which have Flint and vanilla agree on every tick;
//! tools/minecart_bot.py).

use super::environment_tests::join;
use super::redstone_tests::{sim, st, TestSim};
use super::*;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::vehicle::{self, minecart::{self as mc, Cargo}};

pub(super) const GROUND: f64 = -60.0;

pub(super) fn pos(s: &Sim, id: i32) -> [f64; 3] {
    s.mobs.list[&id].pos
}

pub(super) fn vel(s: &Sim, id: i32) -> [f64; 3] {
    s.mobs.list[&id].vel
}

pub(super) fn near(a: [f64; 3], b: [f64; 3], eps: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < eps)
}

/// A world with someone watching from a corner (mobs far from every player do not tick).
pub(super) fn world(name: &str) -> TestSim {
    let mut t = sim(name);
    join(&mut t, [30.5, GROUND, -20.5]);
    t
}

/// Whole game ticks in `tick_one_level`'s order: block ticks, entities, block entities.
pub(super) fn step(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_level();
        s.tick_entities();
        s.tick_mobs();
        s.refresh_tickers();
        s.tick_pistons();
        s.tick_machines();
    }
}

pub(super) fn rails(s: &mut Sim, x: std::ops::RangeInclusive<i32>, y: i32, z: i32, block: &str, props: &[(&str, &str)]) {
    let state = st(block, props);
    for bx in x {
        s.set_block(bx, y, z, state, false);
    }
}

pub(super) const EW: &[(&str, &str)] = &[("shape", "east_west")];

pub(super) fn nbt(text: &str) -> crate::nbt::Compound {
    crate::command::snbt::parse_str(text).ok().unwrap().as_compound().unwrap().clone()
}

/// A cart of a kind at a place, rolling east at a speed.
pub(super) fn cart(s: &mut Sim, kind: &str, at: [f64; 3], speed: f64, more: &str) -> i32 {
    s.summon_nbt(kind, at, &nbt(&format!("{{Motion:[{speed:?}d,0.0d,0.0d]{more}}}"))).unwrap()
}

fn items(s: &Sim, name: &str) -> u32 {
    s.entities.values().map(|e| if let Body::Item { stack, .. } = &e.body { if stack.info().name == name { stack.count as u32 } else { 0 } } else { 0 }).sum()
}

fn chest_count(s: &Sim, id: i32, slot: usize) -> u8 {
    vehicle::chest(&s.mobs.list[&id]).unwrap().items[slot].count
}

fn block_count(s: &mut Sim, p: [i32; 3], slot: usize) -> u8 {
    let inv = s.hopper_inv(p).unwrap();
    s.inv_get(&inv, slot).count
}

fn fill_block(s: &mut Sim, p: [i32; 3], slot: usize, item: &str, n: u8) {
    let inv = s.hopper_inv(p).unwrap();
    s.inv_put(&inv, slot, ItemStack::new(items::item_id(item).unwrap(), n));
}

pub(super) fn events(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        out.push(e);
    }
    out
}

#[test]
fn every_cart_item_has_its_cart() {
    for name in ["minecart", "chest_minecart", "furnace_minecart", "tnt_minecart", "hopper_minecart", "command_block_minecart"] {
        let t = mc::of_item(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(mob::types::get(t).name, name);
        assert!(mc::is_minecart(t));
    }
    assert!(mc::of_item("rail").is_none());
    assert!(mc::is_minecart(ty::SPAWNER_MINECART));
}

#[test]
fn a_cart_rolls_along_rails_and_is_slowed_by_them() {
    let mut t = world("cart-flat");
    rails(&mut t, 1..=15, -60, 4, "rail", EW);
    let c = cart(&mut t, "minecart", [2.5, GROUND, 4.5], 0.3, "");
    step(&mut t, 20);
    // It sits a sixteenth above the ground the rail lies on.
    assert!(near(pos(&t, c), [6.6849817459047, -59.9375, 4.5], 1e-9), "{:?}", pos(&t, c));
    assert!(near(vel(&t, c), [0.13260073016382226, 0.0, 0.0], 1e-12), "{:?}", vel(&t, c));
    assert!(mc::cart(&t.mobs.list[&c]).unwrap().on_rails);
    // A wall at the end of the line stops it dead.
    rails(&mut t, 1..=7, -60, 8, "rail", EW);
    t.set_block(8, -60, 8, st("stone", &[]), false);
    let k = cart(&mut t, "minecart", [2.5, GROUND, 8.5], 0.4, "");
    step(&mut t, 30);
    assert!(near(pos(&t, k), [7.5099999904633, -59.9375, 8.5], 1e-9), "{:?}", pos(&t, k));
    assert_eq!(vel(&t, k), [0.0, 0.0, 0.0]);
}

#[test]
fn powered_rails_push_and_unpowered_ones_brake() {
    let mut t = world("cart-powered");
    rails(&mut t, 1..=10, -61, 8, "redstone_block", &[]);
    rails(&mut t, 1..=10, -60, 8, "powered_rail", &[("shape", "east_west"), ("powered", "true")]);
    rails(&mut t, 11..=30, -60, 8, "rail", EW);
    let b = cart(&mut t, "minecart", [1.5, GROUND, 8.5], 0.05, "");
    rails(&mut t, 1..=15, -60, 12, "rail", EW);
    rails(&mut t, 5..=8, -60, 12, "powered_rail", &[("shape", "east_west"), ("powered", "false")]);
    let c = cart(&mut t, "minecart", [1.5, GROUND, 12.5], 0.4, "");
    step(&mut t, 30);
    assert!(near(pos(&t, b), [12.189971081423, -59.9375, 8.5], 1e-9), "{:?}", pos(&t, b));
    assert!(near(vel(&t, b), [0.9563064173154762, 0.0, 0.0], 1e-12), "{:?}", vel(&t, b));
    assert!(near(pos(&t, c), [5.3359356046763, -59.9375, 12.5], 1e-9), "{:?}", pos(&t, c));
    assert_eq!(vel(&t, c), [0.0, 0.0, 0.0]);
}

#[test]
fn a_cart_follows_slopes_and_curves() {
    let mut t = world("cart-shapes");
    // Down a slope and along.
    rails(&mut t, 2..=3, -60, 16, "stone", &[]);
    rails(&mut t, 2..=3, -59, 16, "rail", EW);
    t.set_block(4, -60, 16, st("rail", &[("shape", "ascending_west")]), false);
    rails(&mut t, 5..=11, -60, 16, "rail", EW);
    let d = cart(&mut t, "minecart", [2.5, -59.0, 16.5], 0.1, "");
    // Round a corner to the south.
    rails(&mut t, 1..=5, -60, 20, "rail", EW);
    t.set_block(6, -60, 20, st("rail", &[("shape", "south_west")]), false);
    for z in 21..=27 {
        t.set_block(6, -60, z, st("rail", &[("shape", "north_south")]), false);
    }
    let e = cart(&mut t, "minecart", [1.5, GROUND, 20.5], 0.35, "");
    step(&mut t, 40);
    assert!(near(pos(&t, d), [5.7545863366836, -59.9375, 16.5], 1e-9), "{:?}", pos(&t, d));
    assert!(near(vel(&t, d), [0.10575404653261389, 0.0, 0.0], 1e-12), "{:?}", vel(&t, d));
    assert!(near(pos(&t, e), [6.5, -59.9375, 22.786878897759653], 1e-9), "{:?}", pos(&t, e));
    assert_eq!(t.mobs.list[&e].yaw, 90.0);
}

#[test]
fn carts_bump_each_other_and_scoop_up_mobs() {
    let mut t = world("cart-bump");
    rails(&mut t, 1..=15, -60, 4, "rail", EW);
    let f = cart(&mut t, "minecart", [2.5, GROUND, 4.5], 0.4, "");
    let g = cart(&mut t, "minecart", [6.5, GROUND, 4.5], 0.0, "");
    // A cart that comes up fast stops dead against a mob in its way (mobs that can be pushed
    // are walls to a cart).
    rails(&mut t, 1..=15, -60, 8, "rail", EW);
    let j = cart(&mut t, "minecart", [2.5, GROUND, 8.5], 0.4, "");
    let pig = t.summon("pig", [6.5, GROUND, 8.5]).unwrap();
    t.mobs.list.get_mut(&pig).unwrap().no_ai = true;
    // One that ends a tick close by while still rolling takes the mob aboard, but never a
    // player.
    rails(&mut t, 1..=15, -60, 12, "rail", EW);
    let slow = cart(&mut t, "minecart", [2.5, GROUND, 12.5], 0.15, "");
    let near_pig = t.summon("pig", [3.74, GROUND, 12.5]).unwrap();
    t.mobs.list.get_mut(&near_pig).unwrap().no_ai = true;
    rails(&mut t, 1..=15, -60, 16, "rail", EW);
    let k = cart(&mut t, "minecart", [2.5, GROUND, 16.5], 0.15, "");
    let (a, _rx) = join(&mut t, [3.74, GROUND, 16.5]);
    step(&mut t, 20);
    // The one that was hit rolls on, the one that hit rolls back.
    assert!(near(pos(&t, f), [4.989368993054, -59.9375, 4.5], 1e-9), "{:?}", pos(&t, f));
    assert!(near(vel(&t, f), [-0.037377649991246376, 0.0, 0.0], 1e-12), "{:?}", vel(&t, f));
    assert!(near(pos(&t, g), [7.0551271633585, -59.9375, 4.5], 1e-9), "{:?}", pos(&t, g));
    assert!(near(vel(&t, g), [0.035531288821186044, 0.0, 0.0], 1e-12), "{:?}", vel(&t, g));
    assert!(near(pos(&t, j), [5.560000002384, -59.9375, 8.5], 1e-9), "{:?}", pos(&t, j));
    assert!(t.passengers_of(j).is_empty());
    assert_eq!(t.passengers_of(slow), vec![near_pig]);
    assert_eq!(t.players[&a].vehicle, None);
    assert!(t.passengers_of(k).is_empty());
}

/// `Entity.push` from a rolling cart: a player is shoved aside, but not off a ladder.
#[test]
fn rolling_carts_shove_players_who_do_not_climb() {
    let mut t = world("cart-shoves");
    for (z, ladder) in [(4, false), (8, true)] {
        rails(&mut t, 1..=5, -60, z, "rail", EW);
        if ladder {
            t.set_block(3, -60, z + 2, st("stone", &[]), true);
            t.set_block(3, -60, z + 1, st("ladder", &[("facing", "north")]), true);
        }
        let c = cart(&mut t, "minecart", [2.5, GROUND, z as f64 + 0.5], 0.15, "");
        let (a, _rx) = join(&mut t, [3.0, GROUND, z as f64 + 1.3]);
        step(&mut t, 1);
        let shoved = t.players[&a].melee.server_vel;
        if ladder {
            assert_eq!(shoved, [0.0; 3]);
            assert_eq!(vel(&t, c)[2], 0.0);
        } else {
            assert!(shoved[2] > 0.03 && shoved[2] < 0.05, "{shoved:?}");
        }
    }
}

#[test]
fn players_ride_carts_and_nudge_them_along() {
    let mut t = world("cart-ride");
    rails(&mut t, 1..=15, -60, 4, "rail", EW);
    let c = t.summon("minecart", [3.5, GROUND, 4.5]).unwrap();
    let (a, _rx) = join(&mut t, [3.5, GROUND, 6.5]);
    step(&mut t, 2);
    t.interact_mob(a, c, 0);
    assert_eq!(t.players[&a].vehicle, Some(c));
    // The seat is 0.1875 up the cart; the player's own seat point is 0.6 up the player.
    let p = t.players[&a].snap.pos;
    assert!((p.y - (-59.9375 + 0.1875 - 0.6)).abs() < 1e-6, "{}", p.y);
    // A second player finds the seat taken.
    let (b, _rb) = join(&mut t, [3.5, GROUND, 2.5]);
    t.interact_mob(b, c, 0);
    assert_eq!(t.players[&b].vehicle, None);
    // Holding forward while looking east rolls the cart east.
    t.players.get_mut(&a).unwrap().snap.pos.yaw = -90.0;
    t.players.get_mut(&a).unwrap().ride_keys = vehicle::boat::key::UP;
    step(&mut t, 60);
    let rolled = pos(&t, c);
    assert!(rolled[0] > 3.8 && rolled[2] == 4.5, "{rolled:?}");
    // Sneaking gets out.
    t.players.get_mut(&a).unwrap().ride_keys = 0;
    t.players.get_mut(&a).unwrap().env.sneaking = true;
    step(&mut t, 1);
    assert_eq!(t.players[&a].vehicle, None);
    assert!(t.passengers_of(c).is_empty());
}

#[test]
fn hits_break_a_cart_into_its_item() {
    let mut t = world("cart-break");
    let (a, _rx) = join(&mut t, [0.5, GROUND, 2.5]);
    // Creative: gone at once, nothing dropped, but a chest still spills.
    t.players.get_mut(&a).unwrap().gamemode = 1;
    let c = t.summon("minecart", [2.5, GROUND, 2.5]).unwrap();
    t.attack(a, c);
    assert!(t.mobs.list[&c].removed);
    assert_eq!(items(&t, "minecart"), 0);
    let c = t.summon_nbt("chest_minecart", [2.5, GROUND, 2.5], &nbt(r#"{Items:[{Slot:4b,id:"minecraft:diamond",count:3}]}"#)).unwrap();
    t.attack(a, c);
    assert!(t.mobs.list[&c].removed);
    assert_eq!((items(&t, "diamond"), items(&t, "chest_minecart")), (3, 0));
    // Survival: a few hits, then the cart's own item.
    t.players.get_mut(&a).unwrap().gamemode = 0;
    let c = t.summon("tnt_minecart", [2.5, GROUND, 2.5]).unwrap();
    let mut hits = 0;
    while !t.mobs.list[&c].removed && hits < 20 {
        t.players.get_mut(&a).unwrap().attack_ticker = 100;
        t.attack(a, c);
        hits += 1;
    }
    assert!((2..=10).contains(&hits), "{hits}");
    assert_eq!(items(&t, "tnt_minecart"), 1);
}

#[test]
fn a_detector_rail_feels_a_cart_and_reads_its_chest() {
    let mut t = world("cart-detector");
    rails(&mut t, 3..=7, -60, 4, "rail", EW);
    let rail = [5, -60, 4];
    t.set_block(5, -60, 4, st("detector_rail", EW), false);
    step(&mut t, 2);
    assert_eq!(t.prop(rail, "powered"), "false");
    let three_stacks = r#"{Items:[{Slot:0b,id:"minecraft:stone",count:64},{Slot:1b,id:"minecraft:stone",count:64},{Slot:2b,id:"minecraft:stone",count:64}]}"#;
    let c = t.summon_nbt("chest_minecart", [5.5, GROUND, 4.5], &nbt(three_stacks)).unwrap();
    step(&mut t, 3);
    assert_eq!(t.prop(rail, "powered"), "true");
    assert_eq!(t.carts_on_detector(rail), vec![c]);
    // A comparator reads how full the chest is: three stacks of 27 slots.
    assert_eq!(t.detector_signal(rail), 2);
    // The rail lets go a second after the cart is gone.
    t.mobs.list.get_mut(&c).unwrap().removed = true;
    step(&mut t, 25);
    assert_eq!(t.prop(rail, "powered"), "false");
    assert_eq!(t.detector_signal(rail), 0);
}

#[test]
fn a_live_activator_rail_works_on_each_kind_of_cart() {
    let mut t = world("cart-activator");
    for z in [4, 8, 12] {
        rails(&mut t, 1..=10, -60, z, "rail", EW);
        t.set_block(5, -61, z, st("redstone_block", &[]), false);
        t.set_block(5, -60, z, st("activator_rail", &[("shape", "east_west"), ("powered", "true")]), false);
    }
    // A rider is shaken out.
    let m = cart(&mut t, "minecart", [1.5, GROUND, 4.5], 0.3, r#",Passengers:[{id:"minecraft:pig",NoAI:1b}]"#);
    step(&mut t, 2);
    assert_eq!(t.passengers_of(m).len(), 1);
    // A hopper cart is switched off while it is on the rail.
    let h = cart(&mut t, "hopper_minecart", [5.5, GROUND, 8.5], 0.0, "");
    // A command block cart runs its command.
    let c = cart(&mut t, "command_block_minecart", [5.5, GROUND, 12.5], 0.0, r#",Command:"setblock 8 -57 12 gold_block""#);
    let count = |t: &Sim| match &mc::cart(&t.mobs.list[&c]).unwrap().cargo {
        Cargo::Command(cmd) => cmd.success_count,
        _ => panic!(),
    };
    step(&mut t, 5);
    assert_eq!(registry().block_of(t.bs([8, -57, 12])).name, "gold_block");
    assert_eq!(count(&t), 1);
    // What the command said is the cart's last output, saved and shown in its data.
    let said = |t: &Sim| format!("{:?}", t.mob_nbt(c).unwrap().get("LastOutput"));
    let shown = |t: &Sim| format!("{:?}", t.mobs.list[&c].data.get(crate::game::mob::types_gen::meta::MINECART_COMMAND_BLOCK_ID_LAST_OUTPUT));
    assert!(said(&t).contains("commands.setblock.success") && shown(&t).contains("commands.setblock.success"), "{}", said(&t));
    // Every four ticks again while it stands there; the block is there now, so that fails.
    step(&mut t, 35);
    assert_eq!(count(&t), 0);
    assert!(said(&t).contains("commands.setblock.failed") && shown(&t).contains("commands.setblock.failed"), "{}", said(&t));
    assert!(t.passengers_of(m).is_empty());
    assert!(matches!(mc::cart(&t.mobs.list[&h]).unwrap().cargo, Cargo::Hopper { enabled: false, .. }));
    assert_eq!(t.mob_nbt(h).unwrap().int("Enabled"), Some(0));
}

#[test]
fn a_lit_tnt_cart_blows_up_and_spares_the_rails() {
    let mut t = world("cart-tnt");
    rails(&mut t, 1..=10, -60, 4, "rail", EW);
    t.set_block(5, -61, 4, st("redstone_block", &[]), false);
    t.set_block(5, -60, 4, st("activator_rail", &[("shape", "east_west"), ("powered", "true")]), false);
    let c = cart(&mut t, "tnt_minecart", [5.5, GROUND, 4.5], 0.0, "");
    step(&mut t, 3);
    let Cargo::Tnt { fuse, .. } = mc::cart(&t.mobs.list[&c]).unwrap().cargo else { panic!() };
    assert!((76..80).contains(&fuse), "{fuse}");
    // Bedrock is told the fuse tick by tick, and that the cart stands on rails.
    t.track_mobs();
    let d = t.mobs.list[&c].data.snapshot();
    assert_eq!((d.fuse, d.on_rails), (fuse, true));
    step(&mut t, 85);
    assert!(!t.mobs.list.contains_key(&c) || t.mobs.list[&c].removed);
    // The ground beside the track is gone; the rails and what they lie on are not.
    assert_eq!(registry().block_of(t.bs([5, -61, 5])).name, "air");
    assert_eq!(registry().block_of(t.bs([4, -60, 4])).name, "rail");
    assert_eq!(registry().block_of(t.bs([6, -60, 4])).name, "rail");
    assert_ne!(registry().block_of(t.bs([4, -61, 4])).name, "air");
    // With the rule off the cart never lights.
    t.rules.set("tnt_explodes", 0);
    rails(&mut t, 1..=10, -60, 20, "rail", EW);
    t.set_block(5, -61, 20, st("redstone_block", &[]), false);
    t.set_block(5, -60, 20, st("activator_rail", &[("shape", "east_west"), ("powered", "true")]), false);
    let c = cart(&mut t, "tnt_minecart", [5.5, GROUND, 20.5], 0.0, "");
    step(&mut t, 5);
    assert!(matches!(mc::cart(&t.mobs.list[&c]).unwrap().cargo, Cargo::Tnt { fuse: -1, .. }));
}

#[test]
fn a_tnt_cart_that_falls_far_blows_up_on_landing() {
    for experiment in [false, true] {
        let mut t = world(if experiment { "cart-tnt-fall-new" } else { "cart-tnt-fall" });
        if experiment {
            t.s.features = crate::game::features::Features::VANILLA.with(crate::game::features::Flag::MinecartImprovements);
        }
        let far = cart(&mut t, "tnt_minecart", [4.5, -52.0, 4.5], 0.0, "");
        // (With the experiment vanilla counts every fall of a cart twice, so two blocks are
        // enough there; one never is.)
        let near = cart(&mut t, "tnt_minecart", [24.5, -59.0, 4.5], 0.0, "");
        step(&mut t, 23);
        assert!(t.mobs.list.contains_key(&far), "{experiment}");
        step(&mut t, 3);
        assert!(!t.mobs.list.contains_key(&far) || t.mobs.list[&far].removed, "{experiment}");
        assert_eq!(registry().block_of(t.bs([4, -61, 4])).name, "air");
        assert!(t.mobs.list.contains_key(&near), "{experiment}");
    }
}

#[test]
fn a_furnace_cart_burns_fuel_and_drives() {
    let mut t = world("cart-furnace");
    rails(&mut t, 8..=30, -60, 4, "rail", EW);
    let o = t.summon_nbt("furnace_minecart", [10.5, GROUND, 4.5], &nbt("{PushX:1.0d,PushZ:0.0d,Fuel:200s}")).unwrap();
    step(&mut t, 50);
    assert!(near(pos(&t, o), [20.299999999991, -59.9375, 4.5], 1e-9), "{:?}", pos(&t, o));
    let saved = t.mob_nbt(o).unwrap();
    assert_eq!(saved.int("Fuel"), Some(150));
    // Coal from a player's hand is three minutes more, and the cart drives away from them.
    let (a, _rx) = join(&mut t, [12.5, GROUND, 8.5]);
    let f = t.summon("furnace_minecart", [12.5, GROUND, 6.5]).unwrap();
    let slot = t.players[&a].inv.selected;
    t.players.get_mut(&a).unwrap().inv.set(slot, ItemStack::new(items::item_id("coal").unwrap(), 2));
    t.interact_mob(a, f, 0);
    let Cargo::Furnace { fuel, push } = &mc::cart(&t.mobs.list[&f]).unwrap().cargo else { panic!() };
    assert_eq!(*fuel, 3600);
    assert!(push[2] < 0.0 && push[0] == 0.0, "{push:?}");
    assert_eq!(t.players[&a].inv.slots[slot].count, 1);
}

#[test]
fn chest_and_hopper_carts_open_their_screens_and_save() {
    let mut t = world("cart-screens");
    let (a, mut rx) = join(&mut t, [0.5, GROUND, 2.5]);
    let chest = t.summon_nbt("chest_minecart", [2.5, GROUND, 2.5], &nbt(r#"{Items:[{Slot:26b,id:"minecraft:stone",count:7}]}"#)).unwrap();
    let hopper = t.summon_nbt("hopper_minecart", [2.5, GROUND, 4.5], &nbt(r#"{Enabled:0b,Items:[{Slot:4b,id:"minecraft:dirt",count:9}]}"#)).unwrap();
    assert_eq!(vehicle::chest(&t.mobs.list[&chest]).unwrap().items.len(), 27);
    assert_eq!(vehicle::chest(&t.mobs.list[&hopper]).unwrap().items.len(), 5);
    t.interact_mob(a, chest, 0);
    assert!(matches!(t.players[&a].menu.sources[..], [menu::Store::Entity(e)] if e == chest));
    assert!(events(&mut rx).iter().any(|e| matches!(&**e, Event::OpenScreen { kind: menu::MenuKind::Chest(3), entity: Some(e), .. } if *e == chest)));
    t.close_screen(a, false);
    t.interact_mob(a, hopper, 0);
    assert!(events(&mut rx).iter().any(|e| matches!(&**e, Event::OpenScreen { kind: menu::MenuKind::Hopper, entity: Some(e), .. } if *e == hopper)));
    t.close_screen(a, false);
    // Saved the way they were read.
    let saved = t.mob_nbt(hopper).unwrap();
    assert_eq!(saved.int("Enabled"), Some(0));
    let list = saved.list("Items").unwrap();
    assert_eq!((list.len(), list[0].as_compound().unwrap().str("id")), (1, Some("minecraft:dirt")));
    let tnt = t.summon_nbt("tnt_minecart", [6.5, GROUND, 2.5], &nbt("{fuse:33,explosion_power:6.0f}")).unwrap();
    let saved = t.mob_nbt(tnt).unwrap();
    assert_eq!((saved.int("fuse"), saved.float("explosion_power")), (Some(33), Some(6.0)));
    let cmd = t.summon_nbt("command_block_minecart", [8.5, GROUND, 2.5], &nbt(r#"{Command:"say hi",SuccessCount:4}"#)).unwrap();
    let saved = t.mob_nbt(cmd).unwrap();
    assert_eq!((saved.str("Command"), saved.int("SuccessCount")), (Some("say hi"), Some(4)));
}

#[test]
fn only_an_operator_in_creative_sets_a_command_cart() {
    let mut t = world("cart-command");
    let (a, mut rx) = join(&mut t, [0.5, GROUND, 2.5]);
    let c = t.summon("command_block_minecart", [2.5, GROUND, 2.5]).unwrap();
    let command = |t: &Sim| match &mc::cart(&t.mobs.list[&c]).unwrap().cargo {
        Cargo::Command(cmd) => cmd.command.clone(),
        _ => panic!(),
    };
    t.players.get_mut(&a).unwrap().gamemode = 1;
    t.set_cart_command(a, c, "say no".into(), true);
    assert_eq!(command(&t), "");
    // Tapping it opens nothing for them either.
    t.interact_mob(a, c, 0);
    assert!(!events(&mut rx).iter().any(|e| matches!(&**e, Event::CommandCartScreen { .. })));
    let name = t.players[&a].snap.name.to_string();
    t.console_command(&format!("op {name}"), false);
    t.interact_mob(a, c, 0);
    assert!(events(&mut rx).iter().any(|e| matches!(&**e, Event::CommandCartScreen { entity } if *entity == c)));
    let mut told = |t: &mut Sim, command: &str| {
        t.set_cart_command(a, c, command.into(), true);
        events(&mut rx).iter().find_map(|e| if let Event::Message { text, .. } = &**e { Some(text.to_plain()) } else { None })
    };
    assert_eq!(told(&mut t, ""), None, "nothing is said of no command");
    t.rules.set("command_blocks_work", 0);
    assert!(told(&mut t, "say yes").is_some_and(|m| m != "Command set: say yes"), "it will not run");
    t.rules.set("command_blocks_work", 1);
    assert_eq!(told(&mut t, "say yes").as_deref(), Some("Command set: say yes"));
    assert_eq!(command(&t), "say yes");
    // Not in survival, operator or not.
    t.players.get_mut(&a).unwrap().gamemode = 0;
    t.set_cart_command(a, c, "say never".into(), true);
    assert_eq!(command(&t), "say yes");
}

#[test]
fn cart_items_and_dispensers_set_carts_on_rails() {
    let mut t = world("cart-place");
    rails(&mut t, 1..=5, -60, 4, "rail", EW);
    let (a, _rx) = join(&mut t, [0.5, GROUND, 2.5]);
    let slot = t.players[&a].inv.selected;
    let stack = ItemStack::new(items::item_id("chest_minecart").unwrap(), 2);
    t.players.get_mut(&a).unwrap().inv.set(slot, stack.clone());
    // Not on plain ground.
    assert!(!t.use_minecart_item(a, 0, [3, -61, 2]));
    assert!(t.use_minecart_item(a, 0, [3, -60, 4]));
    let c = *t.mobs.list.keys().next_back().unwrap();
    assert_eq!(t.mobs.list[&c].ty, ty::CHEST_MINECART);
    assert!(near(pos(&t, c), [3.5, -59.9375, 4.5], 1e-12), "{:?}", pos(&t, c));
    assert_eq!(t.players[&a].inv.slots[slot].count, 1);
    // A dispenser facing a rail sets the cart on it; one facing bare ground does not.
    let n = t.mobs.list.len();
    assert!(t.dispense_minecart([0, -60, 4], update::EAST, &stack));
    let c = *t.mobs.list.keys().next_back().unwrap();
    assert!(near(pos(&t, c), [0.5 + 1.125, -60.0 + 0.1, 4.5], 1e-12), "{:?}", pos(&t, c));
    assert!(!t.dispense_minecart([0, -60, 10], update::EAST, &stack));
    assert_eq!(t.mobs.list.len(), n + 1);
}

#[test]
fn hoppers_fill_and_empty_carts_and_boats() {
    let mut t = world("cart-hoppers");
    let hopper = st("hopper", &[("facing", "down")]);
    // A hopper over a chest cart, and one over a chest boat.
    t.set_block(1, -60, 4, st("rail", EW), false);
    t.set_block(1, -59, 4, hopper, false);
    fill_block(&mut t, [1, -59, 4], 0, "stone", 10);
    let under = t.summon("chest_minecart", [1.5, GROUND, 4.5]).unwrap();
    t.set_block(1, -59, 8, hopper, false);
    fill_block(&mut t, [1, -59, 8], 0, "stone", 10);
    let boat = t.summon("oak_chest_boat", [1.5, GROUND, 8.5]).unwrap();
    // A chest cart and a hopper cart standing on hoppers.
    t.set_block(1, -60, 12, hopper, false);
    t.set_block(1, -59, 12, st("rail", EW), false);
    let over = t.summon_nbt("chest_minecart", [1.5, -59.0, 12.5], &nbt(r#"{Items:[{Slot:3b,id:"minecraft:dirt",count:10}]}"#)).unwrap();
    t.set_block(1, -60, 16, hopper, false);
    t.set_block(1, -59, 16, st("rail", EW), false);
    let hc = t.summon_nbt("hopper_minecart", [1.5, -59.0, 16.5], &nbt(r#"{Items:[{Slot:0b,id:"minecraft:stone",count:10}]}"#)).unwrap();
    // One item on the first tick, then one every eight.
    step(&mut t, 1);
    assert_eq!((chest_count(&t, under, 0), chest_count(&t, boat, 0)), (1, 1));
    assert_eq!((chest_count(&t, over, 3), chest_count(&t, hc, 0)), (9, 9));
    step(&mut t, 16);
    assert_eq!((chest_count(&t, under, 0), chest_count(&t, boat, 0)), (3, 3));
    assert_eq!((block_count(&mut t, [1, -59, 4], 0), block_count(&mut t, [1, -59, 8], 0)), (7, 7));
    assert_eq!((chest_count(&t, over, 3), chest_count(&t, hc, 0)), (7, 7));
    assert_eq!((block_count(&mut t, [1, -60, 12], 0), block_count(&mut t, [1, -60, 16], 0)), (3, 3));
}

/// A hopper with nothing to do sleeps, and whatever would give it something to do wakes it for
/// the very next tick.
#[test]
fn a_sleeping_hopper_wakes_for_whatever_comes() {
    let mut t = world("hopper-sleeps");
    let h = [1, -59, 4];
    let under = [1, -60, 4];
    let cooldown = |t: &mut TestSim| {
        t.hopper_settles(&h);
        match t.containers.get(&h).and_then(|c| c.machine.clone()) {
            Some(crate::game::machine::Machine::Hopper(h)) => h.cooldown,
            _ => panic!("no hopper"),
        }
    };
    let asleep = |t: &mut TestSim, when: &str| {
        step(t, 9);
        assert!(t.tickers.rests(&h), "awake {when}");
    };
    t.set_block(h[0], h[1], h[2], st("hopper", &[("facing", "down")]), false);
    asleep(&mut t, "empty, over nothing");
    // An item falls into it, with nowhere to go on to.
    let drop = |t: &mut TestSim, item: &str, n: u8| {
        t.spawn_entity([1.5, -58.2, 4.5], [0.0; 3], Body::Item { stack: ItemStack::new(items::item_id(item).unwrap(), n), pickup_delay: 10 });
    };
    drop(&mut t, "stone", 3);
    step(&mut t, 1);
    assert_eq!((block_count(&mut t, h, 0), cooldown(&mut t)), (3, 7));
    // Its wait is counted while nobody looks.
    step(&mut t, 3);
    assert_eq!(cooldown(&mut t), 4);
    asleep(&mut t, "full of stone, over nothing");
    // A chest is put under it.
    t.set_block(under[0], under[1], under[2], st("chest", &[]), false);
    step(&mut t, 1);
    assert_eq!((block_count(&mut t, h, 0), block_count(&mut t, under, 0), cooldown(&mut t)), (2, 1, 8));
    step(&mut t, 20);
    assert_eq!((block_count(&mut t, h, 0), block_count(&mut t, under, 0)), (0, 3));
    asleep(&mut t, "empty, over a chest");
    // The chest is full, and then somebody takes something out of it.
    (0..27).for_each(|n| fill_block(&mut t, under, n, "stone", 64));
    fill_block(&mut t, h, 0, "stone", 5);
    asleep(&mut t, "over a full chest");
    fill_block(&mut t, under, 26, "stone", 63);
    step(&mut t, 1);
    assert_eq!((block_count(&mut t, h, 0), block_count(&mut t, under, 26)), (4, 64));
    asleep(&mut t, "over the chest that is full again");
    // Power holds it back, and a cart with a chest comes to stand over it meanwhile.
    t.command_setblock([2, -59, 4], "redstone_block");
    fill_block(&mut t, under, 26, "stone", 60);
    asleep(&mut t, "switched off");
    assert_eq!(block_count(&mut t, h, 0), 4);
    t.command_setblock([2, -59, 4], "air");
    step(&mut t, 40);
    assert_eq!((block_count(&mut t, h, 0), block_count(&mut t, under, 26)), (0, 64));
    asleep(&mut t, "empty once more");
    let over = t.summon_nbt("chest_minecart", [1.5, -58.0, 4.5], &nbt(r#"{NoGravity:1b,Items:[{Slot:3b,id:"minecraft:dirt",count:2}]}"#)).unwrap();
    step(&mut t, 1);
    assert_eq!((block_count(&mut t, h, 0), chest_count(&t, over, 3)), (1, 1));
}

/// A hopper broken and built again before anybody had a turn is the last in line.
#[test]
fn a_hopper_built_again_goes_last() {
    let mut t = world("hopper-again");
    let (a, b) = ([1, -60, 4], [1, -60, 6]);
    t.command_setblock(a, "hopper");
    t.command_setblock(b, "hopper");
    step(&mut t, 1);
    assert_eq!(t.tickers.to_vec(), [a, b]);
    t.command_setblock(a, "air");
    t.command_setblock(a, "hopper");
    step(&mut t, 1);
    assert_eq!(t.tickers.to_vec(), [b, a]);
}

/// Several things that do not stack, in one item (only `/summon` makes those): vanilla puts all
/// into the first free slot, which holds one, and the rest is gone.
#[test]
fn a_hopper_loses_what_a_slot_does_not_hold() {
    let mut t = world("hopper-oversized");
    let h = [1, -60, 4];
    t.set_block(h[0], h[1], h[2], st("hopper", &[("facing", "down")]), false);
    t.spawn_entity([1.5, -59.2, 4.5], [0.0; 3], Body::Item { stack: ItemStack::new(items::item_id("iron_sword").unwrap(), 5), pickup_delay: 10 });
    step(&mut t, 12);
    assert_eq!((0..5).map(|n| block_count(&mut t, h, n)).collect::<Vec<_>>(), [1, 0, 0, 0, 0]);
    assert_eq!(items(&t, "iron_sword"), 0);
}

#[test]
fn a_hopper_cart_pulls_from_above_and_picks_up_items() {
    let mut t = world("cart-hopper-cart");
    // Under a chest: an item every tick, first stack first.
    t.set_block(1, -60, 4, st("rail", EW), false);
    t.set_block(1, -59, 4, st("barrel", &[]), false);
    fill_block(&mut t, [1, -59, 4], 0, "stone", 20);
    fill_block(&mut t, [1, -59, 4], 5, "dirt", 20);
    let c = t.summon("hopper_minecart", [1.5, GROUND, 4.5]).unwrap();
    step(&mut t, 5);
    assert_eq!((chest_count(&t, c, 0), block_count(&mut t, [1, -59, 4], 0)), (5, 15));
    step(&mut t, 20);
    assert_eq!((chest_count(&t, c, 0), chest_count(&t, c, 1)), (20, 5));
    // Switched off (a live activator rail under it) it takes nothing.
    t.set_block(1, -61, 8, st("redstone_block", &[]), false);
    t.set_block(1, -60, 8, st("activator_rail", &[("shape", "east_west"), ("powered", "true")]), false);
    t.set_block(1, -59, 8, st("barrel", &[]), false);
    fill_block(&mut t, [1, -59, 8], 0, "stone", 20);
    let off = t.summon("hopper_minecart", [1.5, GROUND, 8.5]).unwrap();
    step(&mut t, 10);
    assert!(vehicle::chest(&t.mobs.list[&off]).unwrap().items.iter().all(|s| s.is_empty()));
    assert_eq!(block_count(&mut t, [1, -59, 8], 0), 20);
    // Items lying beside a cart go in, one stack a tick.
    t.set_block(1, -60, 12, st("rail", EW), false);
    let d = t.summon("hopper_minecart", [1.5, GROUND, 12.5]).unwrap();
    t.spawn_entity([2.2, GROUND, 12.5], [0.0; 3], Body::Item { stack: ItemStack::new(items::item_id("stone").unwrap(), 3), pickup_delay: 10 });
    t.spawn_entity([0.8, GROUND, 12.5], [0.0; 3], Body::Item { stack: ItemStack::new(items::item_id("dirt").unwrap(), 5), pickup_delay: 10 });
    step(&mut t, 1);
    assert_eq!(items(&t, "stone") + items(&t, "dirt"), 5);
    step(&mut t, 1);
    assert_eq!(items(&t, "stone") + items(&t, "dirt"), 0);
    let got: u32 = vehicle::chest(&t.mobs.list[&d]).unwrap().items.iter().map(|s| s.count as u32).sum();
    assert_eq!(got, 8);
}

/// A spawner minecart's spawner works like a spawner block (`MinecartSpawner.tick` runs
/// `BaseSpawner.serverTick` at the cart's block): it counts down only with a player near,
/// spawns around the cart, restarts its countdown with entity event 1 (not a block event)
/// and keeps it all in the cart's data.
#[test]
fn spawner_minecarts_spawn_mobs() {
    let mut s = sim("cart-spawner");
    s.set_clock(crate::game::time::OVERWORLD, 6000);
    s.rules.set("spawn_mobs", 0);
    let any_light = "custom_spawn_rules:{block_light_limit:[0,15],sky_light_limit:[0,15]}";
    let data = format!(",Delay:5s,SpawnData:{{entity:{{id:\"minecraft:pig\"}},{any_light}}},SpawnPotentials:[]");
    // Out of a player's reach (16 blocks) nothing happens.
    let far = cart(&mut s, "spawner_minecart", [0.5, GROUND, 40.5], 0.0, &data);
    let (_player, mut rx) = join(&mut s, [4.5, GROUND, 0.5]);
    let cart_id = cart(&mut s, "spawner_minecart", [0.5, GROUND, 0.5], 0.0, &data);
    let pigs = |s: &Sim| s.mobs.list.values().filter(|m| m.ty == ty::PIG && !m.removed).count();
    step(&mut s, 5);
    assert_eq!(pigs(&s), 0);
    let mut ticks = 0;
    while pigs(&s) == 0 && ticks < 100 {
        step(&mut s, 1);
        ticks += 1;
    }
    let n = pigs(&s);
    assert!((1..=4).contains(&n), "one round of up to four pigs: {n}");
    assert!(s.mobs.list.values().filter(|m| m.ty == ty::PIG).all(|m| (m.pos[0] - 0.5).abs() <= 4.0 && (m.pos[2] - 0.5).abs() <= 4.0));
    let saved = |s: &Sim, id: i32| crate::game::mob::save::save(&s.mobs.list[&id]);
    let delay = saved(&s, cart_id).int("Delay").unwrap();
    assert!((200..800).contains(&delay), "a new countdown: {delay}");
    assert_eq!(saved(&s, far).int("Delay"), Some(5));
    let mut restarted = false;
    let mut particles = false;
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::MobUpdates(u) => restarted |= u.iter().any(|u| matches!(u, crate::game::mob::track::MobUpdate::Event { id, event: 1 } if *id == cart_id)),
            Event::LevelEvent { java: 2004, x: 0, y: -60, z: 0, .. } => particles = true,
            _ => {}
        }
    }
    assert!(restarted && particles);
}

/// A cart bounces off slime by its own gravity and drag (numbers from vanilla 26.4.1).
#[test]
fn carts_bounce_on_slime() {
    let mut s = world("cart-slime");
    let y = GROUND as i32;
    s.set_block(1, y + 3, 0, st("slime_block", &[]), false);
    let id = cart(&mut s, "minecart", [1.278, GROUND + 5.706, 0.5], 0.0, "");
    let mut speeds = Vec::new();
    for _ in 0..12 {
        step(&mut s, 1);
        speeds.push((vel(&s, id)[1] * 10000.0).round() / 10000.0);
    }
    assert_eq!(speeds[8..], [-0.281, 0.2641, 0.1064, 0.0631]);
}

/// Numbers from vanilla 26.4.1: a cart that lava burns away still bumps the other in that tick,
/// and a boat that rests on a cart when water comes does not drop into it.
#[test]
fn carts_in_the_way_of_boats_and_carts() {
    let mut s = world("cart-in-the-way");
    let y = GROUND as i32;
    s.set_block(2, y + 2, 5, st("lava", &[("level", "10")]), false);
    let a = s.summon_nbt("minecart", [1.123, GROUND + 1.745, 4.716], &nbt("{Motion:[-0.184d,0.0d,0.0d]}")).unwrap();
    let b = s.summon_nbt("chest_minecart", [1.603, GROUND + 1.804, 5.014], &nbt("{Motion:[0.26d,0.0d,-0.248d]}")).unwrap();
    step(&mut s, 1);
    assert!(s.mobs.list.get(&b).is_none_or(|m| m.removed));
    assert!(near(vel(&s, a), [-0.0092, -0.038, -0.1827], 1.0e-4), "{:?}", vel(&s, a));

    let cart = s.summon("chest_minecart", [12.367, GROUND, 1.831]).unwrap();
    let boat = s.summon("oak_boat", [12.943, GROUND + 0.7, 0.915]).unwrap();
    step(&mut s, 2);
    s.set_block_flags([12, y, 0], st("water", &[]), 3);
    step(&mut s, 1);
    assert!(s.mobs.list.contains_key(&cart));
    assert_eq!(((pos(&s, boat)[1] - GROUND) * 1000.0).round(), 700.0);
}

/// `TickRateManager.isEntityFrozen`: `/tick freeze` stops everything but players and what
/// carries them.
#[test]
fn a_frozen_game_goes_on_for_who_rides() {
    let mut t = world("cart-frozen");
    rails(&mut t, 1..=15, -60, 4, "rail", EW);
    rails(&mut t, 1..=15, -60, 8, "rail", EW);
    let ridden = cart(&mut t, "minecart", [2.5, GROUND, 4.5], 0.3, "");
    let empty = cart(&mut t, "minecart", [2.5, GROUND, 8.5], 0.3, "");
    let (p, _rx) = super::environment_tests::join(&mut t, [2.5, -60.0, 6.5]);
    assert!(t.start_riding(p, ridden, true));
    for _ in 0..10 {
        t.tick += 1;
        t.tick_frozen_entities();
    }
    assert!(pos(&t, ridden)[0] > 4.0, "{:?}", pos(&t, ridden));
    assert_eq!(pos(&t, empty)[0], 2.5);
    // TNT too, whose fuse burns on under its rider.
    let tnt = t.summon_nbt("tnt", [8.5, GROUND + 1.0, 12.5], &nbt("{fuse:5}")).unwrap();
    t.tick_frozen_entities();
    assert!(t.entities.contains_key(&tnt));
    t.stop_riding(p);
    assert!(t.start_riding(p, tnt, true));
    for _ in 0..6 {
        t.tick += 1;
        t.tick_frozen_entities();
    }
    assert!(!t.entities.contains_key(&tnt));
}

/// `firstTick` is saved as `HasTicked`, which a summoned cart lacks: it counts as having ticked
/// before, and splashes where one that is put down keeps quiet.
#[test]
fn a_summoned_cart_splashes_in_water() {
    let mut t = world("cart-splash");
    let (_p, mut rx) = super::environment_tests::join(&mut t, [2.5, -60.0, 6.5]);
    t.set_block_flags([4, GROUND as i32, 4], st("water", &[]), 3);
    for (says, heard) in [("{}", 1), ("{NoGravity:1b}", 1), ("{HasTicked:1b}", 0)] {
        super::interact_tests::drain(&mut rx);
        t.summon_nbt("minecart", [4.5, GROUND, 4.5], &nbt(says)).unwrap();
        step(&mut t, 3);
        let evs = super::interact_tests::drain(&mut rx);
        let splashes = evs.iter().filter(|e| matches!(&***e, Event::MobSound { java: "entity.generic.splash", .. })).count();
        assert_eq!(splashes, heard, "{says}");
        t.console_command("kill @e[type=minecart]", false);
    }
}

/// Summoned, hurt and killed before anybody met it: whoever sees it is told so all the same,
/// after they were shown the mob (its cry is the client's to make).
#[test]
fn a_mob_killed_as_it_comes_is_seen_dying() {
    let mut t = world("newborn-dies");
    let (_p, mut rx) = super::environment_tests::join(&mut t, [2.5, -60.0, 6.5]);
    step(&mut t, 2);
    super::interact_tests::drain(&mut rx);
    let id = t.summon_nbt("cow", [4.5, GROUND, 4.5], &nbt("{NoAI:1b}")).unwrap();
    t.console_command("damage @e[type=cow,limit=1] 1 generic", false);
    t.console_command("kill @e[type=cow]", false);
    step(&mut t, 2);
    let mut told = Vec::new();
    for e in super::interact_tests::drain(&mut rx) {
        match &*e {
            Event::MobsShown(l) if l.iter().any(|m| m.id == id) => told.push("shown"),
            Event::MobUpdates(l) => told.extend(l.iter().filter(|u| u.id() == id).filter_map(|u| match u {
                MobUpdate::Damage { .. } => Some("hurt"),
                MobUpdate::Event { event: 3, .. } => Some("dies"),
                _ => None,
            })),
            _ => {}
        }
    }
    assert_eq!(told, ["shown", "hurt", "hurt", "dies"]);
}

/// The rail throws the rider out before the cart turns the way it went: a cart that faced south
/// when it came puts it on the north side.
#[test]
fn a_rider_lands_where_the_cart_pointed_before_it_turned() {
    let mut t = world("cart-throws");
    rails(&mut t, 1..=10, -60, 4, "rail", EW);
    t.set_block(5, -61, 4, st("redstone_block", &[]), false);
    t.set_block(5, -60, 4, st("activator_rail", &[("shape", "east_west"), ("powered", "true")]), false);
    let m = cart(&mut t, "minecart", [5.3, GROUND, 4.5], 0.3, r#",Rotation:[0f,0f],Passengers:[{id:"minecraft:pig",NoAI:1b}]"#);
    let pig = t.passengers_of(m)[0];
    step(&mut t, 1);
    assert_eq!(t.vehicle_of(pig), None);
    assert_eq!(pos(&t, pig), [5.5, GROUND, 3.5]);
}

/// Who dies in a cart is out of it at once: it rolls on as an empty one.
#[test]
fn the_dead_leave_their_seat_at_once() {
    let mut t = world("cart-dead-rider");
    let m = cart(&mut t, "minecart", [5.5, GROUND, 4.5], 0.0, r#",Passengers:[{id:"minecraft:armor_stand"}]"#);
    let stand = t.passengers_of(m)[0];
    assert!(t.hurt_mob(stand, f32::MAX, DamageKind::Kill, None));
    assert!(t.mobs.list[&m].passengers.is_empty());
}

/// What the table says does nothing to mobs and carts does nothing to them.
#[test]
fn blocks_that_mobs_need_not_mind_do_nothing_to_them() {
    use crate::game::mob::{blocks, fluid, motion};
    let mut s = world("minds");
    let all = crate::data::blocks::registry().info.len() as u32;
    let mut some = 0;
    for kind in ["minecart", "oak_boat", "ravager", "bee", "zombie", "spider", "frostbite", "turtle"] {
        let id = s.summon_nbt(kind, [0.5, GROUND, 0.5], &nbt("{Motion:[0.2d,-0.1d,0.1d]}")).unwrap();
        s.with_mob(id, |m, cx| {
            for state in (0..all).map(|b| b as u16) {
                if blocks::minds_mobs(state) {
                    some += 1;
                    continue;
                }
                assert!(!motion::feels(m, cx, state), "{kind} in {state}");
                assert!(!blocks::breaks_fall(state) && fluid::of(state).is_empty(), "{state}");
            }
        });
    }
    assert!(some > 0);
    let minds = |name: &str, props: &[(&str, &str)]| blocks::minds_mobs(st(name, props));
    for name in ["air", "short_grass", "rail", "powered_rail", "activator_rail", "stone", "poppy", "oak_fence", "snow"] {
        assert!(!minds(name, &[]), "{name}");
    }
    for name in ["water", "lava", "cobweb", "ladder", "detector_rail", "stone_pressure_plate", "tripwire", "fire", "cactus", "honey_block", "nether_portal", "lily_pad", "sweet_berry_bush", "powder_snow"] {
        assert!(minds(name, &[]), "{name}");
    }
    assert!(minds("rail", &[("waterlogged", "true")]));
}

/// A yard full of rails, carts of all kinds, mobs and things in the way, by chance; what is there
/// after each tick, to the last bit. Also how often somebody rode, and how often carts pushed each
/// other in the mobs' loop.
fn yard(seed: u64, apart: bool) -> (Vec<String>, u32, u32) {
    use crate::game::mob::Rng;
    let mut s = world(if apart { "yard-apart" } else { "yard" });
    s.rules.set("spawn_mobs", 0);
    s.mobs.carts_apart = apart;
    fastrand::seed(seed);
    let mut rng = Rng::seeded(seed);
    let rail = ["rail", "powered_rail", "powered_rail", "detector_rail", "activator_rail"];
    let shapes = mc::shape::NAMES;
    let there = ["water", "cobweb", "stone", "slime_block", "ice", "honey_block", "soul_sand", "cactus", "oak_slab", "short_grass", "stone_pressure_plate", "hopper", "lava", "hay_block"];
    let line = |s: &mut Sim, rng: &mut Rng| {
        // A line of rails, now and then with a bend, a slope or something in it.
        let (x, z, y, along) = (rng.int(20), rng.int(20), -60 + rng.int(3), rng.int(2));
        let train = rng.int(5) == 0;
        for i in 0..rng.int(14) {
            let (x, z) = if along == 0 { (x + i, z) } else { (x, z + i) };
            let kind = rail[rng.int(5) as usize];
            let bends = if kind == "rail" { 10 } else { 6 };
            let shape = if rng.int(6) == 0 { rng.int(bends) as usize } else { 1 - along as usize };
            let mut props = vec![("shape", shapes[shape])];
            if kind != "rail" {
                props.push(("powered", if rng.int(3) > 0 { "true" } else { "false" }));
            }
            if rng.int(12) == 0 {
                props.push(("waterlogged", "true"));
            }
            s.set_block_flags([x, y - 1, z], st(if rng.int(9) == 0 { "soul_sand" } else { "stone" }, &[]), 2 | 16);
            s.set_block_flags([x, y, z], st(kind, &props), 2 | 16);
            // A train on some of them.
            if train && rng.int(4) > 0 {
                let kind = ["minecart", "chest_minecart", "furnace_minecart"][rng.int(6).min(2) as usize];
                let near = rng.double() * 0.4 - 0.2;
                let at = [x as f64 + 0.5 + near * (1 - along) as f64, y as f64, z as f64 + 0.5 + near * along as f64];
                let v = rng.double() * 1.2 - 0.6;
                let more = if kind == "furnace_minecart" { ",Fuel:200s,PushX:0.1d,PushZ:0.3d" } else { "" };
                s.summon_nbt(kind, at, &nbt(&format!("{{Motion:[{:?}d,0.0d,{:?}d]{more}}}", v * (1 - along) as f64, v * along as f64))).unwrap();
            }
        }
    };
    for _ in 0..24 {
        line(&mut s, &mut rng);
    }
    for _ in 0..16 {
        let b = st(there[rng.int(there.len() as i32) as usize], &[]);
        let at = [rng.int(24), -60 + rng.int(2), rng.int(24)];
        s.set_block_flags(at, b, 2 | 16);
    }
    let kinds = ["minecart", "minecart", "minecart", "chest_minecart", "hopper_minecart", "furnace_minecart", "tnt_minecart", "command_block_minecart", "spawner_minecart", "pig", "zombie", "oak_boat", "armor_stand", "iron_golem"];
    let come = |s: &mut Sim, rng: &mut Rng, n: i32| {
        for _ in 0..n {
            let kind = kinds[rng.int(kinds.len() as i32) as usize];
            let at = [rng.int(24) as f64 + 0.5, GROUND + rng.int(4) as f64 * 0.5, rng.int(24) as f64 + 0.5];
            let v = [rng.double() * 1.2 - 0.6, 0.0, rng.double() * 1.2 - 0.6];
            let more = match kind {
                "furnace_minecart" => ",Fuel:200s,PushX:0.3d,PushZ:0.1d",
                "command_block_minecart" => ",TrackOutput:0b,Command:\"summon item ~ ~1 ~ {Item:{id:stone,count:1}}\"",
                "chest_minecart" => ",Items:[{Slot:0b,id:\"minecraft:stone\",count:64}]",
                _ => "",
            };
            s.summon_nbt(kind, at, &nbt(&format!("{{Motion:[{:?}d,0.0d,{:?}d]{more}}}", v[0], v[2]))).unwrap();
        }
    };
    come(&mut s, &mut rng, 40);
    let (mut lines, mut rode) = (Vec::new(), 0);
    for tick in 0..120 {
        fastrand::seed(seed * 1000 + tick);
        if tick % 20 == 19 {
            come(&mut s, &mut rng, 3);
            line(&mut s, &mut rng);
            let at = [rng.int(24) as f64 + 0.5, GROUND + 1.0, rng.int(24) as f64 + 0.5];
            let stack = ItemStack { id: rng.int(40) as u16 + 1, count: 5, components: None };
            s.spawn_entity(at, [0.0; 3], Body::Item { stack, pickup_delay: 0 });
        }
        step(&mut s, 1);
        lines.push(format!("tick {tick}"));
        for m in s.mobs.list.values() {
            rode += (m.vehicle.is_some()) as u32;
            lines.push(format!("{} {} {:?} {:?} {} {} {} {} {:?} {:?} {:?} {:?} {:?} {:?}", m.id, m.ty, m.pos, m.vel, m.yaw, m.pitch, m.fall_distance, m.fire_ticks, m.on_ground, m.vehicle, m.passengers, mc::cart(m), m.health, m.rng));
        }
        let stack = |e: &Entity| if let Body::Item { stack, .. } = &e.body { (stack.id, stack.count) } else { (0, 0) };
        let mut items: Vec<_> = s.entities.iter().map(|(id, e)| format!("{id} {:?} {:?} {:?}", e.pos, e.vel, stack(e))).collect();
        items.sort();
        lines.extend(items);
        for (x, z) in (0..38).flat_map(|x| (0..38).map(move |z| (x, z))) {
            for y in -61..-56 {
                let b = s.bs([x, y, z]);
                if b != 0 {
                    lines.push(format!("{x} {y} {z} {b}"));
                }
            }
        }
    }
    (lines, rode, s.mobs.shoves.pushed)
}

/// Carts that roll and push each other in the mobs' loop until they touch somebody else
/// (`mob_turns`) come to the same as ones that have a turn of their own each.
#[test]
fn carts_roll_among_mobs_as_by_themselves() {
    let (mut rode, mut pushed) = (0, 0);
    for seed in std::env::var("CARTS").map_or(1..7, |s| s.parse::<u64>().map_or(1..7, |n| n..n + 60)) {
        let apart = std::env::var("AGAIN").is_ok();
        let (a, b) = (yard(seed, true), yard(seed, apart));
        if let Some(i) = a.0.iter().zip(&b.0).position(|(a, b)| a != b) {
            let tick = a.0[..=i].iter().rfind(|l| l.starts_with("tick")).unwrap();
            panic!("seed {seed}, {tick}:\n{}\nagainst\n{}", a.0[i], b.0[i]);
        }
        assert_eq!(a.0.len(), b.0.len(), "seed {seed}");
        rode += a.1;
        pushed += b.2;
    }
    assert!(rode > 0, "nobody was taken in");
    assert!(pushed > 100, "{pushed}: carts hardly met");
}
