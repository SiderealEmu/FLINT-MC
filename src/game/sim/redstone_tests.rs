//! Redstone contraptions run tick by tick on a flat test world (grass top at y = -61).

use super::update::*;
use super::*;
use crate::game::kind;

struct TestSim {
    sim: Sim,
    dir: std::path::PathBuf,
}

impl Drop for TestSim {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl std::ops::Deref for TestSim {
    type Target = Sim;
    fn deref(&self) -> &Sim {
        &self.sim
    }
}

impl std::ops::DerefMut for TestSim {
    fn deref_mut(&mut self) -> &mut Sim {
        &mut self.sim
    }
}

fn sim(name: &str) -> TestSim {
    let dir = std::env::temp_dir().join(format!("flint-redstone-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let world = World::open(&dir, 1, 256).unwrap();
    let mut sim = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default());
    sim.eng.tick_all = true;
    for cx in -2..=2 {
        for cz in -2..=2 {
            sim.world.get_block(cx * 16, 0, cz * 16);
        }
    }
    TestSim { sim, dir }
}

fn st(name: &str, props: &[(&str, &str)]) -> u16 {
    registry().state(name, |k| props.iter().find(|(a, _)| *a == k).map(|(_, v)| *v)).unwrap_or_else(|| panic!("no state {name} {props:?}"))
}

impl Sim {
    /// Place a block like a player would (placement state, flags 3, `setPlacedBy`).
    fn put(&mut self, p: P, state: u16) {
        let s = self.redstone_placement_state(p, state);
        self.set_block_flags(p, s, fl::ALL);
        self.diode_placed(p);
    }

    fn run(&mut self, n: u32) {
        for _ in 0..n {
            self.tick_level();
            self.tick_pistons();
        }
    }

    fn prop(&self, p: P, k: &str) -> &'static str {
        registry().prop(self.bs(p), k).unwrap_or("-")
    }

    fn lit(&self, p: P) -> bool {
        self.prop(p, "lit") == "true"
    }
}

#[test]
fn hash_set_order_matches_java() {
    // Printed by a Java HashSet<BlockPos> holding a position and its six neighbours.
    let cases: [(P, [P; 7]); 3] = [
        ([0, 0, 0], [[0, 0, 0], [0, 0, -1], [-1, 0, 0], [0, 0, 1], [1, 0, 0], [0, -1, 0], [0, 1, 0]]),
        ([5, -60, 7], [[5, -59, 7], [5, -60, 6], [4, -60, 7], [5, -60, 7], [5, -61, 7], [5, -60, 8], [6, -60, 7]]),
        ([-13, 64, -200], [[-13, 63, -200], [-13, 64, -199], [-12, 64, -200], [-13, 64, -200], [-13, 65, -200], [-13, 64, -201], [-14, 64, -200]]),
    ];
    for (p, want) in cases {
        let mut set = vec![p];
        for d in ALL_DIRS {
            set.push(rel(p, d));
        }
        super::redstone::java_hash_order(&mut set);
        assert_eq!(set, want.to_vec(), "around {p:?}");
    }
}

#[test]
fn wire_line_loses_one_per_block() {
    let mut s = sim("line");
    s.put([0, -60, 0], st("redstone_block", &[]));
    for x in 1..=16 {
        s.put([x, -60, 0], st("redstone_wire", &[]));
    }
    for x in 1..=16 {
        assert_eq!(kind::get_int(s.bs([x, -60, 0]), "power"), 16 - x, "wire at x={x}");
    }
    // Pointing east-west as a line.
    assert_eq!(s.prop([5, -60, 0], "east"), "side");
    assert_eq!(s.prop([5, -60, 0], "north"), "none");
    // Removing the source turns everything off.
    s.set_block_flags([0, -60, 0], ids::AIR, fl::ALL);
    for x in 1..=16 {
        assert_eq!(kind::get_int(s.bs([x, -60, 0]), "power"), 0);
    }
}

#[test]
fn wire_climbs_and_falls() {
    let mut s = sim("climb");
    // Steps up onto a block and down the other side.
    s.put([0, -60, 0], st("redstone_block", &[]));
    s.put([1, -60, 0], st("redstone_wire", &[]));
    s.put([2, -60, 0], ids::STONE);
    s.put([2, -59, 0], st("redstone_wire", &[]));
    s.put([3, -60, 0], st("redstone_wire", &[]));
    assert_eq!(s.prop([1, -60, 0], "east"), "up");
    assert_eq!(kind::get_int(s.bs([2, -59, 0]), "power"), 14);
    assert_eq!(kind::get_int(s.bs([3, -60, 0]), "power"), 13);
    // A block above the step cuts the wire going up.
    s.put([1, -59, 0], ids::STONE);
    assert_eq!(s.prop([1, -60, 0], "east"), "side");
    assert_eq!(kind::get_int(s.bs([2, -59, 0]), "power"), 0);
}

#[test]
fn torch_inverts_after_two_ticks() {
    let mut s = sim("torch");
    s.put([0, -60, 0], ids::STONE);
    s.put([1, -60, 0], st("redstone_wall_torch", &[("facing", "east")]));
    s.put([-1, -60, 0], st("lever", &[("face", "wall"), ("facing", "west")]));
    s.run(3);
    assert!(s.lit([1, -60, 0]));
    let lever = s.bs([-1, -60, 0]);
    s.lever_pull(lever, [-1, -60, 0]);
    s.run(1);
    assert!(s.lit([1, -60, 0]), "still lit after one tick");
    s.run(1);
    assert!(!s.lit([1, -60, 0]), "off after two ticks");
    let lever = s.bs([-1, -60, 0]);
    s.lever_pull(lever, [-1, -60, 0]);
    s.run(1);
    assert!(!s.lit([1, -60, 0]));
    s.run(1);
    assert!(s.lit([1, -60, 0]));
}

#[test]
fn repeater_delays_and_lamp_holds() {
    let mut s = sim("repeater");
    s.put([0, -60, 0], st("lever", &[("face", "floor"), ("facing", "north")]));
    s.put([1, -60, 0], st("redstone_wire", &[]));
    s.put([2, -60, 0], st("repeater", &[("facing", "west"), ("delay", "1")]));
    s.put([3, -60, 0], st("redstone_lamp", &[]));
    s.run(2);
    assert!(!s.lit([3, -60, 0]));
    let lever = s.bs([0, -60, 0]);
    s.lever_pull(lever, [0, -60, 0]);
    assert_eq!(kind::get_int(s.bs([1, -60, 0]), "power"), 15);
    s.run(1);
    assert!(!s.lit([3, -60, 0]));
    s.run(1);
    assert_eq!(s.prop([2, -60, 0], "powered"), "true");
    assert!(s.lit([3, -60, 0]), "lamp lights the tick the repeater does");
    let lever = s.bs([0, -60, 0]);
    s.lever_pull(lever, [0, -60, 0]);
    s.run(2);
    assert_eq!(s.prop([2, -60, 0], "powered"), "false");
    // Lamps stay on 4 ticks after losing power.
    s.run(3);
    assert!(s.lit([3, -60, 0]));
    s.run(1);
    assert!(!s.lit([3, -60, 0]));
}

#[test]
fn repeater_locks_from_the_side() {
    let mut s = sim("lock");
    s.put([0, -60, 0], st("repeater", &[("facing", "west")]));
    // A powered repeater pointing into its side.
    s.put([0, -60, -2], st("redstone_block", &[]));
    s.put([0, -60, -1], st("repeater", &[("facing", "north")]));
    s.run(4);
    assert_eq!(s.prop([0, -60, -1], "powered"), "true");
    assert_eq!(s.prop([0, -60, 0], "locked"), "true");
    // Locked: its input does nothing.
    s.put([-1, -60, 0], st("redstone_block", &[]));
    s.run(4);
    assert_eq!(s.prop([0, -60, 0], "powered"), "false");
}

#[test]
fn torch_burns_out_in_a_fast_loop() {
    let mut s = sim("burnout");
    for x in -1..=3 {
        for z in -1..=3 {
            s.put([x, -60, z], ids::STONE);
        }
    }
    s.put([0, -59, 0], ids::STONE);
    s.put([1, -59, 0], st("redstone_wall_torch", &[("facing", "east")]));
    for p in [[2, -59, 0], [2, -59, 1], [2, -59, 2], [1, -59, 2], [0, -59, 2], [0, -59, 1]] {
        s.put(p, st("redstone_wire", &[]));
    }
    assert_eq!(s.prop([0, -59, 1], "north"), "side");
    // Toggles every 2 ticks until 8 toggles in 60 ticks burn it out.
    let mut toggles = 0;
    let mut last = s.lit([1, -59, 0]);
    for _ in 0..60 {
        s.run(1);
        let now = s.lit([1, -59, 0]);
        if now != last {
            toggles += 1;
            last = now;
        }
    }
    assert!(toggles >= 15, "toggled {toggles} times");
    assert!(!s.lit([1, -59, 0]));
    // The torch's own update during the burnout scheduled its next tick first, so the
    // 160-tick restart was dropped (one tick per block): it stays out until updated.
    s.run(200);
    assert!(!s.lit([1, -59, 0]));
    s.put([1, -58, 0], ids::STONE);
    s.run(2);
    assert!(s.lit([1, -59, 0]), "relit by a block update once the toggles expired");
}

#[test]
fn comparator_reads_a_barrel() {
    let mut s = sim("comparator");
    s.put([0, -60, 0], st("barrel", &[]));
    let mut items = vec![item::ItemStack::default(); 27];
    for slot in items.iter_mut().take(10) {
        *slot = item::ItemStack::new(crate::data::items::item_id("cobblestone").unwrap(), 64);
    }
    let mut be = crate::nbt::Compound::new();
    be.insert("Items", super::super::container::write_items(&items));
    s.world.set_block_entity(0, -60, 0, "barrel", be);
    s.put([1, -60, 0], st("comparator", &[("facing", "west")]));
    s.put([2, -60, 0], st("redstone_wire", &[]));
    s.run(1);
    assert_eq!(s.prop([1, -60, 0], "powered"), "true");
    // 10 of 27 slots full: floor(10/27 * 14) + 1.
    assert_eq!(s.comparator_output([1, -60, 0]), 6);
    assert_eq!(kind::get_int(s.bs([2, -60, 0]), "power"), 6);
    // Subtract mode with a side input of 2.
    s.put([1, -60, 2], st("redstone_block", &[]));
    for z in [1] {
        s.put([1, -60, z], st("redstone_wire", &[]));
    }
    s.run(2);
    assert_eq!(kind::get_int(s.bs([1, -60, 1]), "power"), 15);
    // Compare mode: side 15 > input 6, so off.
    assert_eq!(s.prop([1, -60, 0], "powered"), "false");
    assert_eq!(kind::get_int(s.bs([2, -60, 0]), "power"), 0);
}

#[test]
fn observer_pulses_once() {
    let mut s = sim("observer");
    s.put([1, -60, 0], st("observer", &[("facing", "west")]));
    s.put([2, -60, 0], st("redstone_wire", &[]));
    s.run(4);
    assert_eq!(s.prop([1, -60, 0], "powered"), "false");
    s.put([0, -60, 0], ids::STONE);
    s.run(1);
    assert_eq!(s.prop([1, -60, 0], "powered"), "false");
    s.run(1);
    assert_eq!(s.prop([1, -60, 0], "powered"), "true");
    assert_eq!(kind::get_int(s.bs([2, -60, 0]), "power"), 15);
    s.run(2);
    assert_eq!(s.prop([1, -60, 0], "powered"), "false");
    assert_eq!(kind::get_int(s.bs([2, -60, 0]), "power"), 0);
}

#[test]
fn stone_button_stays_pressed_20_ticks() {
    let mut s = sim("button");
    s.put([0, -60, 0], ids::STONE);
    s.put([1, -60, 0], st("stone_button", &[("face", "wall"), ("facing", "east")]));
    s.put([-1, -60, 0], st("redstone_lamp", &[]));
    let b = s.bs([1, -60, 0]);
    assert!(s.button_press(b, [1, -60, 0]));
    // Strongly powers the block it is on, which lights the lamp behind it.
    assert!(s.lit([-1, -60, 0]));
    s.run(19);
    assert_eq!(s.prop([1, -60, 0], "powered"), "true");
    s.run(1);
    assert_eq!(s.prop([1, -60, 0], "powered"), "false");
}

#[test]
fn note_block_plays_on_rising_edge() {
    let mut s = sim("note");
    s.put([0, -60, 0], ids::STONE);
    s.put([0, -59, 0], st("note_block", &[]));
    assert_eq!(s.prop([0, -59, 0], "instrument"), "basedrum");
    s.put([1, -59, 0], st("lever", &[("face", "floor"), ("facing", "north")]));
    let lever = s.bs([1, -59, 0]);
    s.lever_pull(lever, [1, -59, 0]);
    assert_eq!(s.prop([0, -59, 0], "powered"), "true");
    assert_eq!(s.eng.block_events.len(), 1);
    s.run(1);
    assert!(s.eng.block_events.is_empty());
}

#[test]
fn powered_door_opens_both_halves() {
    let mut s = sim("door");
    s.put([0, -60, 0], st("oak_door", &[("half", "lower"), ("facing", "north")]));
    s.put([0, -59, 0], st("oak_door", &[("half", "upper"), ("facing", "north")]));
    s.put([1, -60, 0], st("lever", &[("face", "floor"), ("facing", "north")]));
    let lever = s.bs([1, -60, 0]);
    s.lever_pull(lever, [1, -60, 0]);
    assert_eq!(s.prop([0, -60, 0], "open"), "true");
    assert_eq!(s.prop([0, -59, 0], "open"), "true");
    assert_eq!(s.prop([0, -59, 0], "powered"), "true");
}

#[test]
fn wire_pops_off_without_support() {
    let mut s = sim("pop");
    s.put([0, -60, 0], ids::STONE);
    s.put([0, -59, 0], st("redstone_wire", &[]));
    s.set_block_flags([0, -60, 0], ids::AIR, fl::ALL);
    assert_eq!(s.bs([0, -59, 0]), ids::AIR);
    // It dropped as an item.
    assert_eq!(s.entities.len(), 1);
}

#[test]
fn piston_pushes_and_sticky_piston_pulls() {
    let mut s = sim("piston");
    let name = |s: &TestSim, p: P| registry().block_of(s.bs(p)).name;
    s.put([0, -60, 0], st("piston", &[("facing", "east")]));
    s.put([1, -60, 0], ids::STONE);
    s.put([0, -60, 2], st("sticky_piston", &[("facing", "east")]));
    s.put([1, -60, 2], ids::STONE);
    s.put([-1, -60, 0], st("redstone_block", &[]));
    s.put([-1, -60, 2], st("redstone_block", &[]));
    // The block event runs at the end of the next tick, then the move takes two more.
    s.run(1);
    assert_eq!(name(&s, [1, -60, 0]), "moving_piston");
    s.run(2);
    assert_eq!(s.prop([0, -60, 0], "extended"), "true");
    assert_eq!(name(&s, [1, -60, 0]), "piston_head");
    assert_eq!(s.bs([2, -60, 0]), ids::STONE);
    assert_eq!(s.bs([2, -60, 2]), ids::STONE);
    s.set_block_flags([-1, -60, 0], ids::AIR, fl::ALL);
    s.set_block_flags([-1, -60, 2], ids::AIR, fl::ALL);
    s.run(4);
    assert_eq!(s.prop([0, -60, 0], "extended"), "false");
    assert_eq!(s.bs([1, -60, 0]), ids::AIR, "the plain piston leaves its block");
    assert_eq!(s.bs([2, -60, 0]), ids::STONE);
    assert_eq!(s.bs([1, -60, 2]), ids::STONE, "the sticky piston pulls its block back");
    assert_eq!(s.bs([2, -60, 2]), ids::AIR);
    assert!(s.eng.pistons.map.is_empty());
}

#[test]
fn piston_moves_twelve_blocks_and_pops_torches() {
    let mut s = sim("piston12");
    s.put([0, -60, 0], st("piston", &[("facing", "east")]));
    for x in 1..=13 {
        s.put([x, -60, 0], ids::STONE);
    }
    s.put([0, -60, 2], st("piston", &[("facing", "east")]));
    for x in 1..=12 {
        s.put([x, -60, 2], ids::STONE);
    }
    s.put([13, -60, 2], st("torch", &[]));
    s.put([-1, -60, 0], st("redstone_block", &[]));
    s.put([-1, -60, 2], st("redstone_block", &[]));
    s.run(4);
    assert_eq!(s.prop([0, -60, 0], "extended"), "false", "thirteen blocks are too many");
    assert_eq!(s.prop([0, -60, 2], "extended"), "true");
    assert_eq!(s.bs([13, -60, 2]), ids::STONE);
    assert_eq!(s.entities.len(), 1, "the torch dropped");
}

#[test]
fn moving_blocks_survive_a_save_mid_move() {
    let mut s = sim("pistonsave");
    s.put([0, -60, 0], st("piston", &[("facing", "east")]));
    s.put([1, -60, 0], ids::STONE);
    s.put([-1, -60, 0], st("redstone_block", &[]));
    s.run(1);
    let be = s.world.block_entity(2, -60, 0).expect("moving block entity in the chunk");
    assert_eq!(be.str("id"), Some("minecraft:piston"));
    // Forget the engine's copy: it is picked up again from the chunk.
    s.eng.pistons = Default::default();
    s.adopt_moving([2, -60, 0]);
    s.adopt_moving([1, -60, 0]);
    s.run(3);
    assert_eq!(s.bs([2, -60, 0]), ids::STONE);
}

#[test]
fn scheduled_ticks_survive_a_reload() {
    let dir = std::env::temp_dir().join(format!("flint-redstone-reload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    {
        let world = World::open(&dir, 1, 256).unwrap();
        let mut s = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default());
        s.eng.tick_all = true;
        s.put([0, -60, 0], st("redstone_lamp", &[]));
        s.put([1, -60, 0], st("lever", &[("face", "floor"), ("facing", "north")]));
        let lever = s.bs([1, -60, 0]);
        s.lever_pull(lever, [1, -60, 0]);
        assert!(s.lit([0, -60, 0]));
        s.lever_pull(s.bs([1, -60, 0]), [1, -60, 0]);
        s.run(1);
        s.world.save_all();
    }
    let world = World::open(&dir, 1, 256).unwrap();
    let mut s = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default());
    s.eng.tick_all = true;
    s.world.get_block(0, -60, 0);
    assert!(s.lit([0, -60, 0]));
    s.run(2);
    assert!(s.lit([0, -60, 0]));
    s.run(1);
    assert!(!s.lit([0, -60, 0]), "the saved lamp tick ran after reloading");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `minecraft:name[k=v,...]` with properties sorted by name, like the vanilla driver prints.
fn state_string(state: u16) -> String {
    let r = registry();
    let b = r.block_of(state);
    let mut props: Vec<(&str, &str)> = b.props.iter().map(|p| (p.name, r.prop(state, p.name).unwrap_or(""))).collect();
    props.sort();
    let mut s = format!("minecraft:{}", b.name);
    // Vanilla 26.x saves a block's default state as its bare name.
    if !props.is_empty() && state != b.default {
        s.push('[');
        s.push_str(&props.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(","));
        s.push(']');
    }
    s
}

/// Parse `name[k=v,...]` into the state (unnamed properties at their defaults) and the
/// properties named.
fn parse_state(spec: &str) -> (u16, Vec<String>) {
    let spec = spec.strip_prefix("minecraft:").unwrap_or(spec);
    let (name, props) = match spec.find('[') {
        Some(i) => (&spec[..i], spec[i + 1..].trim_end_matches(']')),
        None => (spec, ""),
    };
    let pairs: Vec<(String, String)> = props.split(',').filter(|p| !p.is_empty()).map(|p| {
        let (k, v) = p.split_once('=').expect("k=v");
        (k.trim().to_string(), v.trim().to_string())
    }).collect();
    let state = registry().state(name, |k| pairs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())).unwrap_or_else(|| panic!("bad state {spec}"));
    (state, pairs.into_iter().map(|(k, _)| k).collect())
}

impl Sim {
    /// Vanilla `/setblock x y z <state>` (replace mode, not strict).
    fn command_setblock(&mut self, p: P, spec: &str) {
        let (input, named) = parse_state(spec);
        let old = self.bs(p);
        let mut s = self.update_from_neighbour_shapes(input, p);
        if crate::data::behavior::air(s) {
            s = input;
        }
        for k in &named {
            if let Some(v) = registry().prop(input, k) {
                s = kind::set_str(s, k, v);
            }
        }
        if !self.set_block_flags(p, s, fl::CLIENTS | fl::SKIP_BE_SIDE_EFFECTS) {
            return;
        }
        // `updateNeighboursOnBlockSet`.
        let ns = self.bs(p);
        if kind::block(old) != kind::block(ns) {
            self.affect_neighbors_after_removal(old, p, false);
        }
        self.update_neighbors_at(p, kind::block(ns));
        if crate::data::behavior::analog_output(ns) {
            self.update_neighbour_for_output_signal(p, kind::block(ns));
        }
    }
}

/// Runs a parity scenario (tools/parity/scenarios) the way tools/parity/vanilla_run.py runs
/// it on vanilla, writing the same per-tick dump:
/// `FLINT_PARITY_SCENARIO=<file> FLINT_PARITY_OUT=<file> cargo test --release parity -- --ignored`
#[test]
#[ignore]
fn parity_scenario() {
    let scen = std::env::var("FLINT_PARITY_SCENARIO").expect("FLINT_PARITY_SCENARIO");
    let out = std::env::var("FLINT_PARITY_OUT").expect("FLINT_PARITY_OUT");
    let mut origin = [0, 0, 0];
    let mut area = [0; 6];
    enum Op {
        Set(P, String),
        Step(u32),
    }
    let mut ops = Vec::new();
    for line in std::fs::read_to_string(&scen).unwrap().lines() {
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let w: Vec<&str> = line.split_whitespace().collect();
        let n = |i: usize| w[i].parse::<i32>().unwrap();
        match w[0] {
            "origin" => origin = [n(1), n(2), n(3)],
            "area" => area = [n(1), n(2), n(3), n(4), n(5), n(6)],
            "set" => ops.push(Op::Set([n(1), n(2), n(3)], w[4].to_string())),
            "step" => ops.push(Op::Step(n(1) as u32)),
            _ => panic!("bad line {line}"),
        }
    }
    let mut s = sim("parity");
    let [ox, oy, oz] = origin;
    let [x0, y0, z0, x1, y1, z1] = area;
    for cx in ((ox + x0 - 32) >> 4)..=((ox + x1 + 32) >> 4) {
        for cz in ((oz + z0 - 32) >> 4)..=((oz + z1 + 32) >> 4) {
            s.world.get_block(cx * 16, 0, cz * 16);
        }
    }
    let mut lines = Vec::new();
    let mut tick = 0;
    let mut keys: Vec<ChunkPos> = Vec::new();
    for x in x0..=x1 {
        for z in z0..=z1 {
            let cp = ChunkPos::of_block(ox + x, oz + z);
            if !keys.contains(&cp) {
                keys.push(cp);
            }
        }
    }
    keys.sort_by_key(|c| (c.x, c.z));
    let record = |s: &mut TestSim, tick: u32, lines: &mut Vec<String>| {
        // The vanilla driver touches a marker block per chunk so every chunk is saved.
        for cp in &keys {
            s.command_setblock([cp.x * 16, 319, cp.z * 16], if tick % 2 == 0 { "stone" } else { "air" });
        }
        for x in x0..=x1 {
            for z in z0..=z1 {
                for y in y0..=y1 {
                    let p = [ox + x, oy + y, oz + z];
                    lines.push(format!("{tick} {} {} {} {}", p[0], p[1], p[2], state_string(s.bs(p))));
                }
            }
        }
        let now = s.world.game_time();
        let mut seen = HashSet::new();
        for x in x0..=x1 {
            for z in z0..=z1 {
                let cp = ChunkPos::of_block(ox + x, oz + z);
                if !seen.insert(cp) {
                    continue;
                }
                let mut c = crate::nbt::Compound::new();
                s.world.ticks.lock().save_chunk(cp, &mut c, now);
                for t in c.list("block_ticks").unwrap_or(&[]) {
                    let crate::nbt::Tag::Compound(t) = t else { continue };
                    let (tx, ty, tz) = (t.int("x").unwrap() as i32, t.int("y").unwrap() as i32, t.int("z").unwrap() as i32);
                    if (ox + x0..=ox + x1).contains(&tx) && (oy + y0..=oy + y1).contains(&ty) && (oz + z0..=oz + z1).contains(&tz) {
                        lines.push(format!("{tick} T {tx} {ty} {tz} {} {} {}", t.str("i").unwrap(), t.int("t").unwrap(), t.int("p").unwrap()));
                    }
                }
            }
        }
        // Moving pistons (their saved block entities: progress is the previous tick's).
        for (p, m) in &s.eng.pistons.map {
            if (ox + x0..=ox + x1).contains(&p[0]) && (oy + y0..=oy + y1).contains(&p[1]) && (oz + z0..=oz + z1).contains(&p[2]) {
                lines.push(format!("{tick} B {} {} {} {} {} {} {} {}", p[0], p[1], p[2], state_string(m.moved), m.dir, m.progress_o, m.extending as u8, m.source as u8));
            }
        }
    };
    for op in ops {
        match op {
            Op::Set([x, y, z], spec) => s.command_setblock([ox + x, oy + y, oz + z], &spec),
            Op::Step(n) => {
                record(&mut s, tick, &mut lines);
                for _ in 0..n {
                    s.tick_level();
                    s.tick_pistons();
                    tick += 1;
                    record(&mut s, tick, &mut lines);
                }
            }
        }
    }
    std::fs::write(&out, lines.join("\n") + "\n").unwrap();
}
