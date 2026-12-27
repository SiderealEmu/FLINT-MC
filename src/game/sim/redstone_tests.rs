//! Redstone contraptions run tick by tick on a flat test world (grass top at y = -61).

use super::update::*;
use super::*;
use crate::game::kind;

pub(super) struct TestSim {
    sim: Sim,
    pub(super) dir: std::path::PathBuf,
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

pub(super) fn sim(name: &str) -> TestSim {
    // (Two tests that say the same name run at the same time.)
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("flint-redstone-{name}-{}-{number}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    sim_of(World::open(&dir, 1, 256).unwrap(), dir)
}

/// The same for a world a test opened in `dir`.
pub(super) fn sim_of(world: Arc<World>, dir: std::path::PathBuf) -> TestSim {
    let mut sim = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default());
    sim.eng.tick_all = true;
    sim.land.all_wait = true;
    // Random ticks only where a test asks for them.
    sim.rules.set("random_tick_speed", 0);
    // Players appear on the world spawn itself (the default radius scatters them).
    sim.rules.set("respawn_radius", 0);
    for cx in -2..=2 {
        for cz in -2..=2 {
            sim.world.get_block(cx * 16, 0, cz * 16);
        }
    }
    TestSim { sim, dir }
}

/// Turns the world into one that was made with an experiment.
pub(super) fn experiment(s: &mut TestSim, id: &str) {
    let f = crate::game::features::Features::from_packs(&[id.to_string()]);
    assert_ne!(f, Default::default(), "no experiment {id}");
    s.sim.s.features = f;
    s.sim.rules.features = f;
}

pub(super) fn st(name: &str, props: &[(&str, &str)]) -> u16 {
    registry().state(name, |k| props.iter().find(|(a, _)| *a == k).map(|(_, v)| *v)).unwrap_or_else(|| panic!("no state {name} {props:?}"))
}

impl Sim {
    /// Place a block like a player would (placement state, flags 3, `setPlacedBy`).
    pub(super) fn put(&mut self, p: P, state: u16) {
        let s = self.redstone_placement_state(p, state);
        self.set_block_flags(p, s, fl::ALL);
        self.diode_placed(p);
    }

    pub(super) fn run(&mut self, n: u32) {
        for _ in 0..n {
            self.tick_level();
            self.tick_pistons();
        }
    }

    pub(super) fn prop(&self, p: P, k: &str) -> &'static str {
        registry().prop(self.bs(p), k).unwrap_or("-")
    }

    fn lit(&self, p: P) -> bool {
        self.prop(p, "lit") == "true"
    }

    /// Every block entity ticks (the test world has no players for them to be near).
    fn tick_block_entities(&mut self) {
        for (_, list) in self.world.tickers() {
            for (_, p) in list {
                if self.ticking.insert(p) {
                    self.tickers.push(p);
                }
            }
        }
        self.tick_machines();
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

/// Every instrument on Bedrock, as Mojang's server tells it (tools/bedrock_diff, `events` with
/// EVENT=notes).
#[test]
fn note_blocks_play_on_bedrock() {
    let mut s = sim("note-bedrock");
    let (_, mut rx) = super::environment_tests::join(&mut s, [5.5, -60.0, 0.5]);
    let p = [0, -59, 0];
    for (below, above, note, extra, shown) in [
        ("stone", "air", 3, 1 << 8 | 3, (1, 3)),
        ("glowstone", "air", 0, 15 << 8, (15, 0)),
        ("copper_block", "air", 24, 16 << 8 | 24, (16, 24)),
        ("exposed_copper", "air", 0, 17 << 8, (17, 0)),
        ("weathered_copper", "air", 0, 18 << 8, (18, 0)),
        ("oxidized_copper", "air", 0, 19 << 8, (19, 0)),
        ("stone", "zombie_head", 5, 20 << 8 | 9, (20, 0)),
        ("stone", "piglin_head", 0, 25 << 8 | 9, (25, 0)),
    ] {
        s.command_setblock([0, -60, 0], below);
        s.command_setblock([0, -58, 0], above);
        s.command_setblock(p, &format!("note_block[note={note}]"));
        s.run(1);
        while rx.try_recv().is_ok() {}
        let state = s.bs(p);
        s.note_attack(state, p);
        s.run(1);
        let (mut sounds, mut notes) = (Vec::new(), Vec::new());
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::LevelSound { name: "note", extra, .. } => sounds.push(*extra),
                Event::BedrockBlockEvent { kind, data, .. } => notes.push((*kind, *data)),
                _ => {}
            }
        }
        assert_eq!((sounds, notes), (vec![extra], vec![shown]), "on {below} under {above}");
    }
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

pub(super) fn stack(name: &str, n: u8) -> item::ItemStack {
    item::ItemStack::new(crate::data::items::item_id(name).unwrap_or_else(|| panic!("no item {name}")), n)
}

impl Sim {
    /// Put a container block down holding these items in its first slots.
    pub(super) fn put_container(&mut self, p: P, state: u16, ty: &str, size: usize, items: &[item::ItemStack]) {
        self.put(p, state);
        let mut all = vec![item::ItemStack::default(); size];
        for (slot, s) in all.iter_mut().zip(items) {
            *slot = s.clone();
        }
        let mut be = crate::nbt::Compound::new();
        be.insert("Items", super::super::container::write_items(&all));
        self.world.set_block_entity(p[0], p[1], p[2], ty, be);
    }

    /// A container's items, live or saved.
    pub(super) fn items_at(&self, p: P) -> Vec<item::ItemStack> {
        if let Some(c) = self.containers.get(&p) {
            return c.items.clone();
        }
        let be = self.world.block_entity(p[0], p[1], p[2]).unwrap_or_default();
        super::super::container::read_items(be.list("Items"), 27)
    }

    pub(super) fn count_of(&self, p: P, name: &str) -> u32 {
        let id = crate::data::items::item_id(name).unwrap();
        self.items_at(p).iter().filter(|s| s.id == id && !s.is_empty()).map(|s| s.count as u32).sum()
    }

    /// Power a block from the side for a moment: it fires once.
    pub(super) fn pulse(&mut self, at: P) {
        self.put(at, st("redstone_block", &[]));
        self.run(5);
        self.put(at, ids::AIR);
        self.run(1);
    }
}

#[test]
fn dropper_passes_items_into_a_chest() {
    let mut s = sim("dropper");
    s.put_container([0, -60, 0], st("dropper", &[("facing", "east")]), "dropper", 9, &[stack("cobblestone", 3)]);
    s.put_container([1, -60, 0], st("chest", &[("facing", "north")]), "chest", 27, &[]);
    s.pulse([0, -60, 1]);
    assert_eq!((s.count_of([0, -60, 0], "cobblestone"), s.count_of([1, -60, 0], "cobblestone")), (2, 1));
    s.pulse([0, -60, 1]);
    assert_eq!((s.count_of([0, -60, 0], "cobblestone"), s.count_of([1, -60, 0], "cobblestone")), (1, 2));
    // Nothing in front: the item flies out instead.
    s.put([1, -60, 0], ids::AIR);
    let before = s.entities.len();
    s.pulse([0, -60, 1]);
    assert_eq!(s.count_of([0, -60, 0], "cobblestone"), 0);
    assert_eq!(s.entities.len(), before + 1);
}

#[test]
fn dispenser_drops_one_item_per_pulse() {
    let mut s = sim("dispenser");
    s.put_container([0, -60, 0], st("dispenser", &[("facing", "up")]), "dispenser", 9, &[stack("dirt", 2)]);
    s.pulse([1, -60, 0]);
    assert_eq!(s.count_of([0, -60, 0], "dirt"), 1);
    assert_eq!(s.entities.len(), 1);
    let e = s.entities.values().next().unwrap();
    assert!((e.pos[1] - (-60.0 + 0.5 + 0.7 - 0.125)).abs() < 1e-9 && e.vel[1] > 0.0);
    // Power reaching the block above counts too (quasi-connectivity), once something
    // next to the dispenser changes.
    s.put([0, -59, 1], st("redstone_block", &[]));
    s.run(5);
    assert_eq!(s.count_of([0, -60, 0], "dirt"), 1);
    s.put([-1, -60, 0], ids::STONE);
    s.run(5);
    assert_eq!(s.count_of([0, -60, 0], "dirt"), 0);
}

#[test]
fn dispenser_fills_bottles_and_waxes_copper() {
    let mut s = sim("dispbottle");
    s.put_container([0, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("glass_bottle", 2), stack("honeycomb", 1)]);
    s.put([1, -60, 0], st("water", &[]));
    // Slots are picked at random: fire until both kinds were used where they apply.
    for _ in 0..20 {
        if s.count_of([0, -60, 0], "glass_bottle") == 1 {
            break;
        }
        s.pulse([0, -60, 1]);
    }
    assert_eq!(s.count_of([0, -60, 0], "glass_bottle"), 1);
    assert_eq!(s.count_of([0, -60, 0], "potion"), 1, "the water bottle goes back into the dispenser");
    let mut s = sim("dispwax");
    s.put_container([0, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("honeycomb", 2)]);
    s.put([1, -60, 0], st("cut_copper_stairs", &[("facing", "south"), ("half", "top")]));
    s.pulse([0, -60, 1]);
    assert_eq!(registry().block_of(s.bs([1, -60, 0])).name, "waxed_cut_copper_stairs");
    assert_eq!((s.prop([1, -60, 0], "facing"), s.prop([1, -60, 0], "half")), ("south", "top"));
    assert_eq!(s.count_of([0, -60, 0], "honeycomb"), 1);
    // Already waxed: the honeycomb is dropped instead.
    s.pulse([0, -60, 1]);
    assert_eq!(s.count_of([0, -60, 0], "honeycomb"), 0);
    assert_eq!(s.entities.len(), 1);
}

/// `bedrock_diff run -only devices`: Mojang's Bedrock server clicks for what a dispenser does
/// and keeps quiet about the buckets, bottles and igniters themselves.
#[test]
fn what_bedrock_hears_of_dispensers() {
    let heard = |from: &'static str, item: &'static str, front: &'static str| {
        let mut s = sim("dispheard");
        let (_, mut rx) = super::environment_tests::join(&mut s, [0.5, -60.0, 4.5]);
        let items: Vec<ItemStack> = if item.is_empty() { vec![] } else { vec![stack(item, 1)] };
        s.put_container([0, -60, 0], st(from, &[("facing", "east")]), from, 9, &items);
        s.put([1, -60, 0], st(front, &[]));
        while rx.try_recv().is_ok() {}
        s.pulse([0, -60, 1]);
        let id = |b: &str| crate::data::java_to_bedrock()[st(b, &[]) as usize] as i32;
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::LevelSound { name, extra, state: 0, .. } => out.push(match *extra {
                    n if n == id(front) => format!("{name} of what is in front"),
                    n if n.abs() > 10_000 => format!("{name} of itself"),
                    n => format!("{name} {n}"),
                }),
                Event::BedrockLevelEvent { id, data, .. } => out.push(format!("{id}/{data}")),
                Event::Sound { bedrock, .. } if !bedrock.is_empty() => out.push(format!("{bedrock}!")),
                _ => {}
            }
        }
        out.sort();
        out.join(", ")
    };
    assert_eq!(heard("dispenser", "", "air"), "block.click.fail of itself");
    assert_eq!(heard("dispenser", "stone", "air"), "2000/5, block.click of what is in front");
    assert_eq!(heard("dropper", "stone", "air"), "2000/5, block.click of itself, block.click of what is in front");
    assert_eq!(heard("dropper", "stone", "chest"), "");
    assert_eq!(heard("dispenser", "arrow", "air"), "1002/78642, 2000/5, block.click -1");
    assert_eq!(heard("dispenser", "egg", "air"), "1002/78642, 2000/5");
    assert_eq!(heard("dispenser", "fire_charge", "air"), "1008/78642, 2000/5");
    assert_eq!(heard("dispenser", "tnt", "air"), "1005/0, 2000/5, block.click -1");
    assert_eq!(heard("dispenser", "water_bucket", "air"), "2000/5, block.click 1000");
    assert_eq!(heard("dispenser", "bucket", "water"), "2000/5, block.click -1");
    assert_eq!(heard("dispenser", "shears", "air"), "2000/5");
    assert_eq!(heard("dispenser", "bone_meal", "air"), "2000/5, block.click.fail 1000");
    assert_eq!(heard("dispenser", "flint_and_steel", "campfire"), "2000/5, block.click.fail -1");
    assert_eq!(heard("dispenser", "flint_and_steel", "candle"), "2000/5, block.click -1, ignite -1");
    assert_eq!(heard("dispenser", "honeycomb", "copper_block"), "2000/5, block.click -1");
    assert_eq!(heard("dispenser", "shulker_box", "air"), "2000/5");
}

/// Found by `tools/parity/dispense_fuzz.py`: a shulker box takes the place of a sculk vein, bone
/// meal grows seagrass in falling water, and a stack too big for its kind is cut.
#[test]
fn dispensers_against_veins_and_falling_water() {
    let mut s = sim("dispveins");
    s.put([2, -60, 0], ids::STONE);
    s.put_container([0, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("shulker_box", 1)]);
    s.put([1, -60, 0], st("sculk_vein", &[("east", "true")]));
    s.pulse([0, -60, 1]);
    assert_eq!(registry().block_of(s.bs([1, -60, 0])).name, "shulker_box");
    s.put([5, -61, 0], ids::STONE);
    s.put_container([5, -59, 0], st("dispenser", &[("facing", "down")]), "dispenser", 9, &[stack("bone_meal", 1)]);
    s.put([5, -60, 0], st("water", &[("level", "8")]));
    s.pulse([5, -59, 1]);
    assert_eq!(s.count_of([5, -59, 0], "bone_meal"), 0);
    s.put_container([8, -60, 0], st("dropper", &[("facing", "up")]), "dropper", 9, &[stack("saddle", 1).with_count(16)]);
    s.pulse([8, -60, 1]);
    assert_eq!(s.count_of([8, -60, 0], "saddle"), 1);
}

#[test]
fn dispenser_places_shulker_boxes_and_charges_anchors() {
    let mut s = sim("dispshulker");
    let mut boxed = stack("red_shulker_box", 1);
    let inner = [stack("diamond", 5)];
    boxed.set_component("container", super::super::container::items_to_component(&inner).unwrap());
    s.put_container([0, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[boxed]);
    s.pulse([0, -60, 1]);
    assert_eq!(registry().block_of(s.bs([1, -60, 0])).name, "red_shulker_box");
    // Grass below the spot: the box faces up.
    assert_eq!(s.prop([1, -60, 0], "facing"), "up");
    assert_eq!(s.count_of([1, -60, 0], "diamond"), 5);
    assert!(s.items_at([0, -60, 0]).iter().all(|i| i.is_empty()));
    let mut s = sim("dispanchor");
    s.put_container([0, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("glowstone", 6)]);
    s.put([1, -60, 0], st("respawn_anchor", &[]));
    for _ in 0..5 {
        s.pulse([0, -60, 1]);
    }
    // Four charges fill it; the fifth pulse does nothing (the glowstone stays).
    assert_eq!(s.prop([1, -60, 0], "charges"), "4");
    assert_eq!(s.count_of([0, -60, 0], "glowstone"), 2);
}

#[test]
fn crafter_crafts_into_the_chest_in_front() {
    let mut s = sim("crafter");
    s.put_container([0, -60, 0], st("crafter", &[("orientation", "east_up")]), "crafter", 9, &[stack("oak_log", 2)]);
    s.put_container([1, -60, 0], st("chest", &[("facing", "north")]), "chest", 27, &[]);
    s.put([0, -60, 1], st("redstone_block", &[]));
    s.run(5);
    assert_eq!(s.count_of([1, -60, 0], "oak_planks"), 4);
    assert_eq!(s.count_of([0, -60, 0], "oak_log"), 1);
    assert_eq!(s.prop([0, -60, 0], "crafting"), "true");
    for _ in 0..6 {
        s.tick_crafter([0, -60, 0]);
    }
    assert_eq!(s.prop([0, -60, 0], "crafting"), "false");
    // Unpowered and powered again: no chest now (what it held falls out), so the planks fly out.
    s.put([0, -60, 1], ids::AIR);
    s.put([1, -60, 0], ids::AIR);
    assert_eq!(s.entities.len(), 1);
    s.run(1);
    s.put([0, -60, 1], st("redstone_block", &[]));
    s.run(5);
    assert_eq!(s.count_of([0, -60, 0], "oak_log"), 0);
    assert_eq!(s.entities.len(), 2);
    // An empty grid makes nothing.
    s.put([0, -60, 1], ids::AIR);
    s.run(1);
    s.put([0, -60, 1], st("redstone_block", &[]));
    s.run(5);
    assert_eq!(s.entities.len(), 2);
}

/// `minecraft:name[k=v,...]` with properties sorted by name, like the vanilla driver prints.
#[test]
fn rails_join_curve_and_slope() {
    let mut s = sim("rails");
    let rail = |sh: &str| st("rail", &[("shape", sh)]);
    s.put([0, -60, 0], rail("north_south"));
    s.put([1, -60, 0], rail("north_south"));
    assert_eq!((s.prop([0, -60, 0], "shape"), s.prop([1, -60, 0], "shape")), ("east_west", "east_west"));
    // A third rail to the south turns the first into a curve.
    s.put([0, -60, 1], rail("north_south"));
    assert_eq!(s.prop([0, -60, 0], "shape"), "south_east");
    // A rail one block up next to the end of a line makes it slope.
    s.put([3, -60, 0], ids::STONE);
    s.put([3, -59, 0], rail("north_south"));
    s.put([2, -60, 0], rail("north_south"));
    assert_eq!(s.prop([2, -60, 0], "shape"), "ascending_east");
    assert_eq!(s.prop([3, -59, 0], "shape"), "east_west");
    // Rails need ground: taking the stone away drops the upper rail.
    s.set_block_flags([3, -60, 0], ids::AIR, fl::ALL);
    assert_eq!(registry().block_of(s.bs([3, -59, 0])).name, "air");
}

#[test]
fn powered_rails_carry_power_eight_rails() {
    let mut s = sim("poweredrail");
    for x in 0..11 {
        s.put([x, -60, 0], st("powered_rail", &[("shape", "east_west")]));
    }
    s.put([0, -60, 1], st("redstone_block", &[]));
    let on: Vec<&str> = (0..11).map(|x| s.prop([x, -60, 0], "powered")).collect();
    assert_eq!(on, ["true", "true", "true", "true", "true", "true", "true", "true", "true", "false", "false"]);
    s.set_block_flags([0, -60, 1], ids::AIR, fl::ALL);
    assert!((0..11).all(|x| s.prop([x, -60, 0], "powered") == "false"));
}

#[test]
fn tripwire_hooks_attach_and_trip() {
    let mut s = sim("tripwire");
    s.put([-1, -60, 0], ids::STONE);
    s.put([5, -60, 0], ids::STONE);
    s.put([0, -60, 0], st("tripwire_hook", &[("facing", "east")]));
    for x in 1..4 {
        s.put([x, -60, 0], st("tripwire", &[]));
    }
    s.put([4, -60, 0], st("tripwire_hook", &[("facing", "west")]));
    assert_eq!((s.prop([0, -60, 0], "attached"), s.prop([4, -60, 0], "attached")), ("true", "true"));
    assert!((1..4).all(|x| s.prop([x, -60, 0], "attached") == "true"));
    assert_eq!(s.prop([2, -60, 0], "east"), "true");
    // An item on the string powers both hooks, and the wall behind them.
    s.spawn_entity([2.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: stack("dirt", 1), pickup_delay: 10 });
    s.tick_entities();
    assert_eq!((s.prop([0, -60, 0], "powered"), s.prop([4, -60, 0], "powered")), ("true", "true"));
    assert_eq!(s.direct_signal_to([-1, -60, 0]), 15);
    let ids_: Vec<i32> = s.entities.keys().copied().collect();
    for id in ids_ {
        s.entities.remove(&id);
    }
    s.run(11);
    assert_eq!(s.prop([2, -60, 0], "powered"), "false");
    assert_eq!((s.prop([0, -60, 0], "powered"), s.prop([4, -60, 0], "powered")), ("false", "false"));
    // Cutting the string trips the hooks once, then they detach.
    s.set_block_flags([2, -60, 0], ids::AIR, fl::ALL);
    assert_eq!(s.prop([0, -60, 0], "powered"), "true");
    s.run(11);
    assert_eq!((s.prop([0, -60, 0], "powered"), s.prop([0, -60, 0], "attached")), ("false", "false"));
    assert_eq!(s.prop([1, -60, 0], "attached"), "false");
    // Shears disarm a string: breaking it then detaches the hooks without powering them.
    s.put([2, -60, 0], st("tripwire", &[]));
    assert_eq!(s.prop([4, -60, 0], "attached"), "true");
    let w = s.bs([3, -60, 0]);
    s.wire_player_will_destroy(0, [3, -60, 0], w, true);
    s.set_block_flags([3, -60, 0], ids::AIR, fl::ALL);
    assert_eq!((s.prop([4, -60, 0], "powered"), s.prop([4, -60, 0], "attached")), ("false", "false"));
}

#[test]
fn daylight_detector_follows_the_sun() {
    let mut s = sim("daylight");
    s.put([0, -60, 0], st("daylight_detector", &[]));
    s.set_clock(0, 6000);
    let d = s.bs([0, -60, 0]);
    s.daylight_update(d, [0, -60, 0]);
    assert_eq!(s.prop([0, -60, 0], "power"), "15");
    s.set_clock(0, 18000);
    let d = s.bs([0, -60, 0]);
    s.daylight_update(d, [0, -60, 0]);
    assert_eq!(s.prop([0, -60, 0], "power"), "0");
    // Inverted, it gives 15 minus the sky light.
    let inv = kind::set_bool(s.bs([0, -60, 0]), "inverted", true);
    s.set_block_flags([0, -60, 0], inv, fl::CLIENTS);
    s.daylight_update(inv, [0, -60, 0]);
    assert_eq!(s.prop([0, -60, 0], "power"), "11");
    // Where there is no sky it has no turn of its own.
    s.enter(Dim::Nether);
    s.set_block_flags([0, 70, 0], st("daylight_detector", &[("inverted", "true")]), fl::CLIENTS);
    s.worlds.overworld.set_game_time(20);
    s.tick_daylight_detector([0, 70, 0]);
    assert_eq!(s.prop([0, 70, 0], "power"), "0");
}

impl Sim {
    /// An item entity at `pos` (on the ground when `ground`); its id.
    fn drop_item_at(&mut self, pos: [f64; 3], ground: bool) -> i32 {
        self.spawn_entity(pos, [0.0; 3], Body::Item { stack: stack("dirt", 1), pickup_delay: 10 });
        let id = *self.entities.keys().max().unwrap();
        self.entities.get_mut(&id).unwrap().on_ground = ground;
        id
    }
}

#[test]
fn pistons_push_launch_and_drag_entities() {
    let mut s = sim("pistonents");
    // A piston pushes an item out of the block in front of it, and on past the stone.
    s.put([0, -60, 0], st("piston", &[("facing", "east")]));
    s.put([1, -60, 0], ids::STONE);
    let item = s.drop_item_at([2.5, -60.0, 0.5], true);
    s.put([0, -60, 1], st("redstone_block", &[]));
    s.run(4);
    assert_eq!(registry().block_of(s.bs([2, -60, 0])).name, "stone");
    let x = s.entities[&item].pos[0];
    assert!(x >= 3.0 + 0.125 - 1e-6 && x < 3.8, "pushed clear of the stone: {x}");
    // A slime block pushed up launches what sits on it.
    s.put([0, -60, 4], st("piston", &[("facing", "up")]));
    s.put([0, -59, 4], st("slime_block", &[]));
    let ball = s.drop_item_at([0.5, -58.0, 4.5], true);
    s.put([1, -60, 4], st("redstone_block", &[]));
    s.run(4);
    assert_eq!(s.entities[&ball].vel[1], 1.0);
    // A honey block pushed sideways takes what stands on it along (up in the air, where it
    // sticks to nothing).
    s.put([0, -58, 8], st("piston", &[("facing", "east")]));
    s.put([1, -58, 8], st("honey_block", &[]));
    let rider = s.drop_item_at([1.5, -57.0625, 8.5], true);
    super::environment_tests::join(&mut s, [12.5, -60.0, 12.5]);
    s.put([0, -58, 9], st("redstone_block", &[]));
    for _ in 0..4 {
        // (Between two pushes it has to land again.)
        s.tick += 1;
        s.tick_entities();
        s.run(1);
    }
    let x = s.entities[&rider].pos[0];
    assert!((x - 2.5).abs() < 0.05, "dragged one block east: {x}");
}

#[test]
fn dispenser_hatches_spawn_eggs() {
    let mut s = sim("dispegg");
    s.put_container([0, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("pig_spawn_egg", 2)]);
    s.pulse([0, -60, 1]);
    assert_eq!(s.count_of([0, -60, 0], "pig_spawn_egg"), 1);
    let pigs: Vec<[f64; 3]> = s.mobs.list.values().filter(|m| m.t.name == "pig").map(|m| m.pos).collect();
    assert_eq!(pigs, vec![[1.5, -60.0, 0.5]]);
}

pub(super) fn state_string(state: u16) -> String {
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
pub(super) fn parse_state(spec: &str) -> (u16, Vec<String>) {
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
    pub(super) fn command_setblock(&mut self, p: P, spec: &str) {
        let (spec, tag) = match spec.find('{') {
            Some(i) => (&spec[..i], Some(&spec[i..])),
            None => (spec, None),
        };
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
        let changed = self.set_block_flags(p, s, fl::CLIENTS | fl::SKIP_BE_SIDE_EFFECTS);
        if let Some(tag) = tag {
            // The block entity's items (`{Items:[{Slot:0b,id:"minecraft:x",count:2},...]}`),
            // then `setChanged`.
            let ty = crate::data::block_entities::of(registry().block_index(self.bs(p))).expect("block entity");
            let mut items = vec![item::ItemStack::default(); super::super::container::size_of(ty)];
            let body = tag.trim_start_matches("{Items:[").trim_end_matches("]}");
            for e in body.split("},{").filter(|e| !e.is_empty()) {
                let (mut slot, mut id, mut count) = (0usize, "", 1u8);
                for kv in e.trim_matches(|c| c == '{' || c == '}').split(',') {
                    let (k, v) = kv.split_once(':').unwrap();
                    match k {
                        "Slot" => slot = v.trim_end_matches('b').parse().unwrap(),
                        "id" => id = v.trim_matches('"').trim_start_matches("minecraft:"),
                        "count" => count = v.parse().unwrap(),
                        _ => {}
                    }
                }
                items[slot] = stack(id, count);
            }
            self.containers.remove(&p);
            let mut be = self.world.block_entity(p[0], p[1], p[2]).unwrap_or_default();
            be.insert("Items", super::super::container::write_items(&items));
            self.world.set_block_entity(p[0], p[1], p[2], ty, be);
            self.contents_changed(p);
        } else if !changed {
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
/// With `PARITY_EXPERIMENT=<name>` the world has that experiment.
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
    if let Ok(id) = std::env::var("PARITY_EXPERIMENT") {
        experiment(&mut s, &id);
    }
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
                s.world.here().ticks.lock().save_chunk(cp, &mut c, now);
                for t in c.list("block_ticks").unwrap_or(&[]) {
                    let crate::nbt::Tag::Compound(t) = t else { continue };
                    let (tx, ty, tz) = (t.int("x").unwrap() as i32, t.int("y").unwrap() as i32, t.int("z").unwrap() as i32);
                    if (ox + x0..=ox + x1).contains(&tx) && (oy + y0..=oy + y1).contains(&ty) && (oz + z0..=oz + z1).contains(&tz) {
                        lines.push(format!("{tick} T {tx} {ty} {tz} {} {} {}", t.str("i").unwrap(), t.int("t").unwrap(), t.int("p").unwrap()));
                    }
                }
                for t in c.list("fluid_ticks").unwrap_or(&[]) {
                    let crate::nbt::Tag::Compound(t) = t else { continue };
                    let (tx, ty, tz) = (t.int("x").unwrap() as i32, t.int("y").unwrap() as i32, t.int("z").unwrap() as i32);
                    if (ox + x0..=ox + x1).contains(&tx) && (oy + y0..=oy + y1).contains(&ty) && (oz + z0..=oz + z1).contains(&tz) {
                        lines.push(format!("{tick} F {tx} {ty} {tz} {} {}", t.str("i").unwrap(), t.int("t").unwrap()));
                    }
                }
            }
        }
        // Container contents.
        for x in x0..=x1 {
            for z in z0..=z1 {
                for y in y0..=y1 {
                    let p = [ox + x, oy + y, oz + z];
                    let st = s.bs(p);
                    if crate::data::block_entities::of(registry().block_index(st)).is_none_or(|t| super::super::container::size_of(t) == 27 && !matches!(t, "chest" | "trapped_chest" | "barrel" | "shulker_box")) {
                        continue;
                    }
                    for (slot, it) in s.items_at(p).iter().enumerate() {
                        if !it.is_empty() {
                            lines.push(format!("{tick} I {} {} {} {slot} minecraft:{} {}", p[0], p[1], p[2], it.info().name, it.count));
                        }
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
                    s.tick_entities();
                    s.tick_pistons();
                    s.tick_block_entities();
                    tick += 1;
                    record(&mut s, tick, &mut lines);
                }
            }
        }
    }
    std::fs::write(&out, lines.join("\n") + "\n").unwrap();
}

// ---------------------------------------------------------------- fluids

#[test]
fn water_spreads_and_drains() {
    let mut s = sim("water");
    let w = |l: &str| st("water", &[("level", l)]);
    s.command_setblock([0, -60, 0], "water");
    s.run(40);
    assert_eq!(s.bs([0, -60, 0]), crate::data::generated::WATER);
    assert_eq!(s.bs([1, -60, 0]), w("1"));
    assert_eq!(s.bs([7, -60, 0]), w("7"));
    assert_eq!(s.bs([3, -60, 4]), w("7"));
    assert_eq!(s.bs([8, -60, 0]), crate::data::generated::AIR);
    s.command_setblock([0, -60, 0], "air");
    s.run(60);
    assert_eq!(s.bs([1, -60, 0]), crate::data::generated::AIR);
    assert_eq!(s.bs([6, -60, 0]), crate::data::generated::AIR);
}

#[test]
fn water_heads_for_the_nearest_hole() {
    let mut s = sim("waterhole");
    s.command_setblock([3, -61, 0], "air");
    s.command_setblock([0, -60, 0], "water");
    s.run(5);
    // Only the side towards the hole gets water at first.
    assert_eq!(s.prop([1, -60, 0], "level"), "1");
    assert_eq!(s.bs([-1, -60, 0]), crate::data::generated::AIR);
    assert_eq!(s.bs([0, -60, 1]), crate::data::generated::AIR);
    s.run(15);
    assert_eq!(s.prop([3, -61, 0], "level"), "8", "falling water fills the hole");
}

#[test]
fn two_sources_make_a_third_and_waterlog_a_slab() {
    let mut s = sim("infinite");
    s.command_setblock([-1, -60, 0], "water");
    s.command_setblock([1, -60, 0], "water");
    s.command_setblock([0, -60, 2], "oak_slab[type=bottom]");
    s.command_setblock([-1, -60, 2], "water");
    s.command_setblock([1, -60, 2], "water");
    s.run(20);
    assert_eq!(s.bs([0, -60, 0]), crate::data::generated::WATER);
    assert_eq!(s.prop([0, -60, 2], "waterlogged"), "true");
}

#[test]
fn lava_and_water_harden() {
    let mut s = sim("lavawater");
    let name = |s: &TestSim, p: P| registry().block_of(s.bs(p)).name;
    // A lava source next to water: obsidian.
    s.command_setblock([-20, -60, -20], "water");
    s.command_setblock([-19, -60, -20], "lava");
    assert_eq!(name(&s, [-19, -60, -20]), "obsidian");
    // Lava falling onto water: stone.
    s.command_setblock([20, -61, -20], "water");
    s.command_setblock([20, -59, -20], "lava");
    // Flowing lava touching water: cobblestone.
    s.command_setblock([0, -60, 20], "lava");
    s.run(31);
    assert_eq!(s.prop([1, -60, 20], "level"), "2");
    s.command_setblock([2, -60, 20], "water");
    assert_eq!(name(&s, [1, -60, 20]), "cobblestone");
    s.run(40);
    assert_eq!(name(&s, [20, -61, -20]), "stone");
}

#[test]
fn bubble_columns_follow_the_block_below() {
    let mut s = sim("bubbles");
    s.command_setblock([0, -61, 0], "soul_sand");
    s.command_setblock([3, -61, 0], "magma_block");
    for y in [-60, -59] {
        for (x, z) in [(-1, 0), (1, 0), (0, -1), (0, 1), (2, 0), (4, 0), (3, -1), (3, 1)] {
            s.command_setblock([x, y, z], "stone");
        }
        s.command_setblock([0, y, 0], "water");
        s.command_setblock([3, y, 0], "water");
    }
    s.run(25);
    assert_eq!(state_string(s.bs([0, -59, 0])), "minecraft:bubble_column[drag=false]");
    assert_eq!(state_string(s.bs([3, -59, 0])), "minecraft:bubble_column");
    s.command_setblock([0, -61, 0], "dirt");
    s.run(10);
    assert_eq!(s.bs([0, -59, 0]), crate::data::generated::WATER);
}

#[test]
fn dispensers_fill_and_empty_buckets() {
    let mut s = sim("dispbucket");
    // A water bucket pours a source; an empty bucket takes it back.
    s.put_container([0, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("water_bucket", 1)]);
    s.pulse([0, -60, 1]);
    assert_eq!(s.bs([1, -60, 0]), crate::data::generated::WATER);
    assert_eq!(s.count_of([0, -60, 0], "bucket"), 1);
    s.pulse([0, -60, 1]);
    assert_eq!(s.bs([1, -60, 0]), crate::data::generated::AIR);
    assert_eq!(s.count_of([0, -60, 0], "water_bucket"), 1);
    // Waterlogging: a water bucket into a slab, then back out.
    s.command_setblock([6, -60, 0], "oak_slab[type=bottom]");
    s.put_container([5, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("water_bucket", 1)]);
    s.pulse([5, -60, 1]);
    assert_eq!(s.prop([6, -60, 0], "waterlogged"), "true");
    s.pulse([5, -60, 1]);
    assert_eq!(s.prop([6, -60, 0], "waterlogged"), "false");
    // Several empty buckets: the filled one goes into a free slot.
    s.command_setblock([11, -60, 0], "lava");
    s.put_container([10, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("bucket", 3)]);
    s.pulse([10, -60, 1]);
    assert_eq!(s.bs([11, -60, 0]), crate::data::generated::AIR);
    assert_eq!(s.count_of([10, -60, 0], "bucket"), 2);
    assert_eq!(s.count_of([10, -60, 0], "lava_bucket"), 1);
    // Powder snow goes where there is air, and nowhere else.
    s.put_container([15, -60, 0], st("dispenser", &[("facing", "east")]), "dispenser", 9, &[stack("powder_snow_bucket", 1)]);
    s.pulse([15, -60, 1]);
    assert_eq!(s.bs([16, -60, 0]), st("powder_snow", &[]));
    assert_eq!(s.count_of([15, -60, 0], "bucket"), 1);
}

/// Bedrock draws a push from the arm, the blocks that go along and where they go.
#[test]
fn bedrock_is_told_what_a_piston_moves() {
    let mut s = sim("bedrock_piston");
    let (id, mut rx) = super::environment_tests::join(&mut s, [8.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    s.command_setblock([0, -60, 0], "sticky_piston[facing=east]");
    s.command_setblock([1, -60, 0], "stone");
    super::interact_tests::drain(&mut rx);
    let told = |rx: &mut _| {
        let mut out = Vec::new();
        for e in super::interact_tests::drain(rx) {
            match &*e {
                Event::PistonArm { state, attached, .. } => out.push(format!("arm {state} {attached:?}")),
                Event::BedrockMovingBlock { pos, moved, expanding, .. } => out.push(format!("{} to {pos:?} {expanding}", registry().block_of(*moved).name)),
                Event::BedrockPistonHead { pos, .. } => out.push(format!("head {pos:?}")),
                _ => {}
            }
        }
        out
    };
    s.command_setblock([-1, -60, 0], "redstone_block");
    s.run(5);
    assert_eq!(told(&mut rx), ["arm 1 [[1, -60, 0]]", "stone to [2, -60, 0] true", "head [1, -60, 0]", "arm 2 []"]);
    s.command_setblock([-1, -60, 0], "air");
    s.run(5);
    assert_eq!(told(&mut rx), ["arm 3 [[2, -60, 0]]", "stone to [1, -60, 0] false", "arm 0 []"]);
}
