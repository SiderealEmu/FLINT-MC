//! Minecarts in a world with the `minecart_improvements` experiment
//! (mob/vehicle/cart_track.rs, sim/cart_track.rs), and falls passed on to riders. The exact
//! numbers come from a vanilla 26.4.1 server (tools/parity/entities/carts_new*.txt and
//! falls.txt, which have Flint and vanilla agree on every tick).

use super::environment_tests::join;
use super::minecart_tests::{EW, GROUND, cart, events, nbt, near, pos, rails, step, vel, world};
use super::redstone_tests::{TestSim, st};
use super::update::fl;
use super::*;
use crate::game::features::{Features, Flag};
use crate::game::mob::track::MobUpdate;

/// A world made with the experiment, with someone watching.
fn new_world(name: &str) -> TestSim {
    let mut t = world(name);
    let f = Features::VANILLA.with(Flag::MinecartImprovements);
    t.s.features = f;
    t.rules.features = f;
    t
}

fn rot(s: &Sim, id: i32) -> [f32; 2] {
    let m = &s.mobs.list[&id];
    [m.yaw.rem_euclid(360.0), m.pitch]
}

fn health(s: &Sim, id: i32) -> f32 {
    s.mobs.list[&id].health
}

#[test]
fn carts_roll_and_brake_like_the_experiment() {
    let mut t = new_world("cart-new-flat");
    rails(&mut t, 1..=15, -60, 4, "rail", EW);
    rails(&mut t, 1..=10, -61, 8, "redstone_block", &[]);
    rails(&mut t, 1..=10, -60, 8, "powered_rail", &[("shape", "east_west"), ("powered", "true")]);
    rails(&mut t, 11..=30, -60, 8, "rail", EW);
    rails(&mut t, 1..=15, -60, 12, "rail", EW);
    rails(&mut t, 5..=8, -60, 12, "powered_rail", &[("shape", "east_west"), ("powered", "false")]);
    let a = cart(&mut t, "minecart", [2.5, GROUND, 4.5], 0.3, "");
    let b = cart(&mut t, "minecart", [1.5, GROUND, 8.5], 0.05, "");
    let c = cart(&mut t, "minecart", [1.5, GROUND, 12.5], 0.4, "");
    step(&mut t, 1);
    // It sits a tenth above the ground the rail lies on.
    assert!(near(pos(&t, a), [2.7925, -59.9, 4.5], 1e-9), "{:?}", pos(&t, a));
    step(&mut t, 19);
    assert!(near(pos(&t, a), [7.1485541414368, -59.9, 4.5], 1e-9), "{:?}", pos(&t, a));
    assert!(near(vel(&t, a), [0.18080630406573003, 0.0, 0.0], 1e-12), "{:?}", vel(&t, a));
    // Powered rails take it up to the speed limit, unpowered ones stop it.
    assert!(near(pos(&t, b), [9.3952695442526, -59.9, 8.5], 1e-9), "{:?}", pos(&t, b));
    assert!(near(pos(&t, c), [5.267958436586, -59.9, 12.5], 1e-9), "{:?}", pos(&t, c));
    assert_eq!(vel(&t, c), [0.0, 0.0, 0.0]);
}

#[test]
fn carts_lean_into_slopes_and_turn_with_curves() {
    let mut t = new_world("cart-new-shapes");
    rails(&mut t, 2..=3, -60, 16, "stone", &[]);
    rails(&mut t, 2..=3, -59, 16, "rail", EW);
    rails(&mut t, 4..=4, -60, 16, "rail", &[("shape", "ascending_west")]);
    rails(&mut t, 5..=11, -60, 16, "rail", EW);
    rails(&mut t, 1..=5, -60, 20, "rail", EW);
    rails(&mut t, 6..=6, -60, 20, "rail", &[("shape", "south_west")]);
    for z in 21..=27 {
        rails(&mut t, 6..=6, -60, z, "rail", &[("shape", "north_south")]);
    }
    let d = cart(&mut t, "minecart", [2.5, -59.0, 16.5], 0.1, "");
    let e = cart(&mut t, "minecart", [1.5, GROUND, 20.5], 0.35, "");
    step(&mut t, 20);
    assert!(near(pos(&t, d), [4.0573305461636, -58.9573205461636, 16.5], 1e-9), "{:?}", pos(&t, d));
    assert!(near(vel(&t, d), [0.06808126802191, -0.06808126802191, 0.0], 1e-12), "{:?}", vel(&t, d));
    assert_eq!(rot(&t, d), [0.0, 45.0]);
    assert!(near(pos(&t, e), [6.5, -59.9, 21.2162063836807], 1e-9), "{:?}", pos(&t, e));
    assert!(near(vel(&t, e), [0.0, 0.0, 0.21094068807668512], 1e-12), "{:?}", vel(&t, e));
    assert_eq!(rot(&t, e), [270.0, 0.0]);
}

#[test]
fn an_activator_rail_shakes_the_rider_out_before_the_cart_rolls_on() {
    let mut t = new_world("cart-new-eject");
    rails(&mut t, 1..=10, -60, 54, "rail", EW);
    rails(&mut t, 5..=5, -61, 54, "redstone_block", &[]);
    rails(&mut t, 5..=5, -60, 54, "activator_rail", &[("shape", "east_west"), ("powered", "true")]);
    let m = cart(&mut t, "minecart", [1.5, GROUND, 54.5], 0.3, r#",Passengers:[{id:"minecraft:pig",NoAI:1b}]"#);
    let pig = t.mobs.list[&m].passengers[0];
    step(&mut t, 11);
    assert_eq!(t.vehicle_of(pig), Some(m));
    // On the tick the cart reaches the rail the pig is set down beside it, and in the same
    // tick the cart gets the push a mob that close gives.
    step(&mut t, 1);
    assert_eq!(t.vehicle_of(pig), None);
    assert!(near(pos(&t, pig), [4.5, -60.0, 54.5], 1e-9), "{:?}", pos(&t, pig));
    assert!(near(pos(&t, m), [5.0305664396496, -59.9, 54.5], 1e-9), "{:?}", pos(&t, m));
    assert!(near(vel(&t, m), [0.33937643071602264, 0.0, 0.0], 1e-12), "{:?}", vel(&t, m));
}

#[test]
fn the_speed_rule_lets_carts_cross_several_rails_a_tick() {
    let mut t = new_world("cart-new-fast");
    t.rules.set("max_minecart_speed", 40);
    rails(&mut t, 1..=20, -61, 4, "redstone_block", &[]);
    rails(&mut t, 1..=20, -60, 4, "powered_rail", &[("shape", "east_west"), ("powered", "true")]);
    rails(&mut t, 21..=30, -60, 4, "rail", EW);
    let a = cart(&mut t, "minecart", [1.5, GROUND, 4.5], 0.1, "");
    let mut rx = join(&mut t, [4.5, GROUND, 8.5]).1;
    step(&mut t, 30);
    assert!(near(pos(&t, a), [25.4151840556556, -59.9, 4.5], 1e-9), "{:?}", pos(&t, a));
    assert!(near(vel(&t, a), [1.148328613957517, 0.0, 0.0], 1e-12), "{:?}", vel(&t, a));
    // Java players get the way it took, rail by rail, and it ends where the cart is.
    let steps: Vec<_> = events(&mut rx)
        .into_iter()
        .filter_map(|e| match &*e {
            Event::MobUpdates(list) => {
                list.iter().rev().find_map(|u| if let MobUpdate::CartSteps { id, steps } = u { (*id == a).then(|| steps.clone()) } else { None })
            }
            _ => None,
        })
        .collect();
    assert!(steps.len() >= 9, "{}", steps.len());
    assert!(steps.last().unwrap().len() > 3, "{:?}", steps.last());
}

#[test]
fn a_cart_from_a_dispenser_settles_on_the_slope() {
    let mut t = new_world("cart-new-item");
    rails(&mut t, 3..=6, -60, 4, "stone", &[]);
    rails(&mut t, 2..=2, -60, 4, "rail", &[("shape", "ascending_east")]);
    rails(&mut t, 1..=1, -60, 4, "dispenser", &[("facing", "east")]);
    let stack = ItemStack::new(items::item_id("chest_minecart").unwrap(), 1);
    assert!(t.dispense_minecart([1, -60, 4], update::EAST, &stack));
    let id = *t.mobs.list.keys().next_back().unwrap();
    // It turns with the slope at once, and slides down until the dispenser stops it.
    assert_eq!(rot(&t, id), [0.0, -45.0]);
    step(&mut t, 30);
    assert!(near(pos(&t, id), [2.4900000095367, -59.4099899904635, 4.5], 1e-9), "{:?}", pos(&t, id));
    assert_eq!(rot(&t, id), [0.0, -45.0]);
}

const COW: &str = r#"{id:"minecraft:cow",Health:40f,attributes:[{id:"minecraft:max_health",base:40d},{id:"minecraft:movement_speed",base:0d}]}"#;

/// A falling mount or vehicle with a cow on it.
fn falling(t: &mut TestSim, kind: &str, y: f64, z: f64) -> (i32, i32) {
    let own = if kind.contains("minecart") || kind.contains("boat") {
        String::new()
    } else {
        r#"Health:40f,attributes:[{id:"minecraft:max_health",base:40d},{id:"minecraft:movement_speed",base:0d}],"#.to_string()
    };
    let id = t.summon_nbt(kind, [2.5, y, z], &nbt(&format!("{{{own}Passengers:[{COW}]}}"))).unwrap();
    // (Dice that are the same every time: one tick in 900 a horse heals a point, also the one it
    // lands in.)
    t.mobs.list.get_mut(&id).unwrap().rng = crate::game::mob::Rng::seeded(z.to_bits());
    (id, t.mobs.list[&id].passengers[0])
}

/// The lowest health each mob has while the game runs. A horse heals a point in one tick of
/// 900, which may be the one it lands in: their dice fall the same in every tick here.
fn lowest(t: &mut TestSim, ticks: usize, ids: &[i32]) -> Vec<f32> {
    let mut low = vec![f32::MAX; ids.len()];
    for _ in 0..ticks {
        for id in ids {
            t.mobs.list.get_mut(id).unwrap().rng = mob::Rng::seeded(1);
        }
        step(t, 1);
        for (low, &id) in low.iter_mut().zip(ids) {
            *low = low.min(health(t, id));
        }
    }
    low
}

#[test]
fn riders_take_the_fall_of_what_carries_them() {
    let mut t = world("rider-falls");
    let (cow, on_cow) = falling(&mut t, "cow", -50.0, 4.5);
    let (horse, on_horse) = falling(&mut t, "horse", -48.0, 10.5);
    let (low, on_low) = falling(&mut t, "horse", -54.5, 16.5);
    let (hen, on_hen) = falling(&mut t, "chicken", -50.0, 22.5);
    let (_, in_boat) = falling(&mut t, "oak_boat", -50.0, 28.5);
    let (_, in_cart) = falling(&mut t, "minecart", -50.0, 34.5);
    let got = lowest(&mut t, 60, &[cow, on_cow, horse, on_horse, low, on_low, hen, on_hen, in_boat, in_cart]);
    assert_eq!(got[..2], [33.0, 33.0], "cow");
    // A horse minds a fall less than its rider; one that does not hurt the horse spares both.
    assert_eq!(got[2..4], [37.0, 31.0], "horse");
    assert_eq!(got[4..6], [40.0, 40.0], "horse, a low fall");
    assert_eq!(got[6..8], [40.0, 40.0], "chicken");
    assert_eq!(got[8], 40.0, "boat");
    // A cart lands before the last stretch of its fall is counted; with the experiment it
    // counts every stretch twice.
    assert_eq!(got[9], 34.0, "minecart");
    let mut t = new_world("rider-falls-new");
    let (_, in_cart) = falling(&mut t, "minecart", -50.0, 34.5);
    step(&mut t, 60);
    assert_eq!(health(&t, in_cart), 24.0);
}

#[test]
fn a_player_takes_the_fall_of_a_mount() {
    let mut t = world("player-falls");
    let id = join(&mut t, [2.5, GROUND, 4.5]).0;
    t.players.get_mut(&id).unwrap().gamemode = 0;
    let horse = t.summon_nbt("horse", [2.5, -48.0, 4.5], &nbt(r#"{Tame:1b,Health:40f,attributes:[{id:"minecraft:max_health",base:40d}]}"#)).unwrap();
    let before = t.players[&id].health;
    assert!(t.start_riding(id, horse, true));
    assert!(lowest(&mut t, 60, &[horse])[0] < 40.0);
    assert!(t.players[&id].health < before, "{} {}", t.players[&id].health, before);
    // Whoever cannot be hurt does not mind.
    let c = join(&mut t, [2.5, GROUND, 40.5]).0;
    t.players.get_mut(&c).unwrap().gamemode = 1;
    t.player_fell(c, 20.0, 1.0, 20.0, DamageKind::Fall, [2.5, GROUND, 40.5]);
    assert_eq!(t.players[&c].health, 20.0);
}

/// `AbstractMinecart.move` with the experiment, called by a piston: the cart takes in the pig it
/// is pushed at.
#[test]
fn a_pushed_cart_picks_up_a_pig() {
    let mut t = new_world("cart-new-piston");
    rails(&mut t, 5..=5, -60, 4, "piston", &[("facing", "east")]);
    let c = cart(&mut t, "minecart", [6.5, GROUND, 4.5], 0.0, "");
    let pig = t.summon_nbt("pig", [7.7, GROUND, 4.5], &nbt("{NoAI:1b}")).unwrap();
    step(&mut t, 2);
    assert!(t.mobs.list[&c].passengers.is_empty());
    t.set_block_flags([4, -60, 4], st("redstone_block", &[]), fl::ALL);
    step(&mut t, 4);
    assert_eq!(t.mobs.list[&c].passengers, [pig]);
    // It stopped at the pig, 0.26 on; what was left of the way is more than a piston may move it
    // in one tick. The next tick took it 0.51 further.
    assert!(near(pos(&t, c), [7.27, GROUND, 4.5], 1e-6), "{:?}", pos(&t, c));
}

/// `DetectorRailBlock.entityInside` between two stretches of the way: the powered rail behind it
/// is live when the cart gets there in the same tick.
#[test]
fn a_detector_rail_powers_the_next_one_before_the_cart_is_there() {
    let mut t = new_world("cart-new-detector");
    rails(&mut t, 5..=5, -60, 4, "detector_rail", EW);
    rails(&mut t, 6..=6, -60, 4, "powered_rail", &[("shape", "east_west"), ("powered", "false")]);
    rails(&mut t, 7..=12, -60, 4, "rail", EW);
    let a = cart(&mut t, "minecart", [5.8, GROUND, 4.5], 0.3, "");
    step(&mut t, 1);
    assert!(vel(&t, a)[0] > 0.3, "{:?}", vel(&t, a));
}
