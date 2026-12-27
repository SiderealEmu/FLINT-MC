//! Blocks of plugins that grow by themselves (`custom-block.growth`): crops, and anything
//! else that goes through the values of one of its properties at random ticks and with bone
//! meal; and what trees are made of: saplings (`custom-block.sapling`; the tree is made in
//! `growth.rs`) and leaves that go away far from a trunk. What a plant stands on is
//! `data::blocks::stands_on`, asked wherever vanilla asks whether a plant survives.

use super::update::*;
use super::*;
use crate::data::blocks::{self, Fed, Look, flag, registry};

/// How far from a trunk leaves still hold on, from one to the next.
const HOLD: usize = 6;

impl Sim {
    /// The random tick of a plugin block that grows, or of its leaves. False when it is no such
    /// block.
    pub(super) fn plugin_random_tick(&mut self, state: u16, p: P) -> bool {
        let Some(c) = blocks::custom_of(state).filter(|c| c.growth.is_some() || c.sapling.is_some() || c.decays) else { return false };
        if blocks::may_decay(state) && !self.held_by_a_trunk(p) {
            self.drop_block_resources(state, p);
            self.remove_block(p, false);
            return true;
        }
        let due = |one_in: u32| fastrand::u32(0..one_in) == 0;
        match (&c.growth, &c.sapling) {
            (Some(g), _) if blocks::grown(state, 1).is_some() => {
                if due(g.one_in) && self.light_to_grow(g.light, state, p) {
                    self.plugin_grow(state, p, 1);
                }
            }
            (_, Some(tree)) if due(tree.one_in) && self.light_to_grow(tree.light, state, p) => _ = self.plugin_tree(tree, state, p),
            _ => {}
        }
        true
    }

    /// The light a block grows in is the light where it is, and above it for a solid one, which
    /// is dark inside.
    fn light_to_grow(&self, least: u8, state: u16, p: P) -> bool {
        let solid = blocks::custom_of(state).is_some_and(|c| c.look == Look::Solid);
        least == 0 || self.raw_brightness(if solid { rel(p, UP) } else { p }) >= least as i32
    }

    fn plugin_grow(&mut self, state: u16, p: P, steps: usize) {
        if let Some(next) = blocks::grown(state, steps) {
            self.set_block_flags(p, next, fl::CLIENTS);
        }
    }

    /// Whether leaves are within `HOLD` blocks of a trunk, from leaves to leaves. (Vanilla's
    /// keep that number in their state. These look for the trunk when their turn comes, which
    /// costs no states and nothing while a tree stands or falls.)
    fn held_by_a_trunk(&self, p: P) -> bool {
        let far = HOLD as i32;
        // (Nothing is known of a trunk where the land is not loaded.)
        if ![[-far, -far], [-far, far], [far, -far], [far, far]].iter().all(|c| self.world.is_loaded(ChunkPos::of_block(p[0] + c[0], p[2] + c[1]))) {
            return true;
        }
        let holds = crate::data::items::tags().block("prevents_nearby_leaf_decay");
        let mut seen = std::collections::HashSet::from([p]);
        let mut edge = vec![p];
        for _ in 0..HOLD {
            for from in std::mem::take(&mut edge) {
                for d in ALL_DIRS {
                    let q = rel(from, d);
                    if !seen.insert(q) {
                        continue;
                    }
                    let there = self.bs(q);
                    if holds.is_some_and(|t| t.contains(kind::block(there))) {
                        return true;
                    }
                    if blocks::custom_of(there).map_or_else(|| registry().prop(there, "persistent").is_some(), |c| c.decays) {
                        edge.push(q);
                    }
                }
            }
        }
        false
    }

    /// Whether bone meal helps the plugin block: it grows with it, and has not grown up yet, or
    /// is a sapling that has, or a plant whose plugin says what bone meal does to it.
    pub(super) fn plugin_bonemeal_valid(&self, state: u16, p: P) -> bool {
        let Some(c) = blocks::custom_of(state) else { return false };
        if blocks::grown(state, 1).is_some() {
            return c.growth.is_some_and(|g| g.bone_meal);
        }
        match c.plant.and_then(|p| p.bone_meal) {
            Some(Fed::Another) => true,
            Some(Fed::Into(plant)) => self.plant_with_room(plant, p).is_some(),
            None => c.sapling.is_some_and(|t| t.bone_meal),
        }
    }

    /// The first state of the block of this id, if it could stand here in place of a plant: with
    /// air above for one two blocks high.
    fn plant_with_room(&self, id: &str, p: P) -> Option<u16> {
        let r = registry();
        let to = r.block(id.strip_prefix("minecraft:").unwrap_or(id))?.default;
        let tall = r.prop(to, "half") == Some("lower");
        let up = rel(p, UP);
        ((!tall || self.in_height(up[1]) && r.info(self.bs(up)).has(flag::AIR)) && self.survives_here(to, p)).then_some(to)
    }

    /// Bone meal on it: as much of the way as wheat goes, which has 7 steps and takes 2 to 5 of
    /// them; a sapling turns into its tree in 45 of 100 cases, as vanilla's do. False when it is
    /// no plugin block that grows.
    pub(super) fn plugin_perform_bonemeal(&mut self, state: u16, p: P) -> bool {
        if let Some(all) = blocks::steps_to_grow(state).filter(|_| blocks::grown(state, 1).is_some()) {
            let wheat = fastrand::usize(2..6);
            self.plugin_grow(state, p, ((all * wheat * 2 + 7) / 14).max(1));
            return true;
        }
        let own = blocks::custom_of(state);
        match own.and_then(|c| c.plant?.bone_meal) {
            Some(Fed::Another) => {
                let content = crate::plugin::content::get();
                if let Some(stack) = own.zip(content).and_then(|(b, c)| Some(c.stack(c.item(b.name)?, 1))) {
                    self.pop_resource(p[0], p[1], p[2], stack);
                }
                return true;
            }
            Some(Fed::Into(plant)) => {
                match self.plant_with_room(plant, p) {
                    Some(to) if registry().prop(to, "half").is_some() => self.place_double_plant(to, p, fl::CLIENTS),
                    Some(to) => {
                        self.set_and_update(p, to);
                    }
                    None => {}
                }
                return true;
            }
            None => {}
        }
        let Some(tree) = own.and_then(|c| c.sapling.as_ref()) else { return blocks::growth_of(state).is_some() };
        if fastrand::f32() < 0.45 {
            self.plugin_tree(tree, state, p);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::environment_tests::join;
    use super::super::redstone_tests::{sim, st};
    use super::*;
    use crate::data::behavior;
    use crate::data::blocks::{Sapling, TEST_CRATE, TEST_HERB, TEST_LEAVES, TEST_SAPLING, TEST_SHRUB, TEST_SPROUT, Tree};
    use crate::plugin::content::{self, tests::with_test_blocks};

    fn herb(age: &str) -> u16 {
        st(TEST_HERB, &[("age", age)])
    }

    /// What lies around, by the plugin items' ids, sorted; and it is gone then.
    fn dropped(s: &mut Sim) -> Vec<(String, u8)> {
        let c = content::get().unwrap();
        let mut out: Vec<_> = s
            .entities
            .values()
            .filter_map(|e| match &e.body {
                Body::Item { stack, .. } => Some((c.of(stack).map_or(stack.info().name.to_string(), |i| i.id.clone()), stack.count)),
                _ => None,
            })
            .collect();
        s.entities.retain(|_, e| !matches!(e.body, Body::Item { .. }));
        out.sort();
        out
    }

    /// Placed with its item on what the plugin says it stands on, which is sand and what
    /// flowers stand on; it comes off when that goes, and when water reaches it.
    #[test]
    fn a_plant_stands_where_its_plugin_says() {
        let _content = with_test_blocks();
        let c = content::get().unwrap();
        let mut s = sim("plugin_plant_stands");
        let (id, _rx) = join(&mut s, [2.5, -60.0, 2.5]);
        s.players.get_mut(&id).unwrap().gamemode = 0;
        let slot = s.players[&id].inv.selected;
        s.players.get_mut(&id).unwrap().inv.set(slot, c.stack(c.item(TEST_HERB).unwrap(), 9));
        s.console_command("setblock 1 -61 0 minecraft:sand", false);
        s.console_command("setblock 2 -61 0 minecraft:stone", false);
        s.console_command("setblock 3 -61 0 minecraft:farmland", false);
        for x in 0..4 {
            s.use_item_on(id, 0, x, -61, 0, 1, [0.5, 1.0, 0.5], false);
        }
        let there: Vec<bool> = (0..4).map(|x| s.bs([x, -60, 0]) == herb("0")).collect();
        assert_eq!(there, [true, true, false, true], "on grass, sand, stone, farmland");
        assert_eq!(s.players[&id].inv.held().count, 6);
        // Nobody bumps into it, it breaks at a touch, and light goes through.
        let info = registry().info(herb("0"));
        assert!(!behavior::solid(herb("0")) && info.hardness == 0.0 && info.dampening == 0, "{} {}", info.hardness, info.dampening);
        // A plant that says nothing of its own stands where vanilla's do.
        assert_eq!(blocks::stands_on(herb("0"), st("sand", &[])), Some(true));
        assert_eq!(blocks::stands_on(herb("0"), st("stone", &[])), Some(false));
        assert_eq!(blocks::stands_on(st("dandelion", &[]), st("stone", &[])), None);

        s.console_command("setblock 1 -61 0 minecraft:stone", false);
        s.console_command("setblock 3 -61 0 minecraft:air", false);
        assert_eq!([s.bs([1, -60, 0]), s.bs([3, -60, 0])], [0, 0], "the ground is gone");
        assert_eq!(dropped(&mut s), [(TEST_HERB.to_string(), 1), (TEST_HERB.to_string(), 1)]);
        s.console_command("setblock 0 -60 1 minecraft:water", false);
        s.run(12);
        assert_ne!(s.bs([0, -60, 0]), herb("0"), "washed away");
        assert_eq!(dropped(&mut s), [(TEST_HERB.to_string(), 1)]);
    }

    /// It goes through its ages at random ticks, in light only, and then stays as it is.
    #[test]
    fn a_plant_grows_at_random_ticks() {
        let _content = with_test_blocks();
        let mut s = sim("plugin_plant_grows");
        let at = [0, -60, 0];
        let flags: Vec<bool> = ["0", "1", "2"].iter().map(|age| registry().info(herb(age)).has(flag::RANDOM_TICKS)).collect();
        assert_eq!(flags, [true, true, false], "a grown one has nothing left to do");
        s.set_block_flags(at, herb("0"), fl::ALL);
        let mut seen = vec![s.bs(at)];
        let mut ticks = 0;
        while s.bs(at) != herb("2") && ticks < 200 {
            let state = s.bs(at);
            s.random_tick(state, at);
            seen.push(s.bs(at));
            ticks += 1;
        }
        seen.dedup();
        assert_eq!(seen, [herb("0"), herb("1"), herb("2")], "after {ticks} random ticks");
        for _ in 0..50 {
            s.random_tick(herb("2"), at);
        }
        assert_eq!(s.bs(at), herb("2"));
        // In the dark it does not: a plant in a box of stone.
        for d in 0..6 {
            s.set_block_flags(rel([0, -50, 0], d), st("stone", &[]), fl::ALL);
        }
        s.set_block_flags([0, -50, 0], herb("0"), fl::CLIENTS | fl::KNOWN_SHAPE);
        s.run(2);
        for _ in 0..50 {
            s.random_tick(herb("0"), [0, -50, 0]);
        }
        assert_eq!(s.bs([0, -50, 0]), herb("0"));
        // Other plugin blocks have no random tick to take.
        assert!(!s.plugin_random_tick(st(TEST_CRATE, &[]), at) && !s.plugin_random_tick(st("wheat", &[]), at));
    }

    /// Bone meal takes it on, and is not used up on a grown one. What it drops is what the
    /// plugin says of the age it has.
    #[test]
    fn bone_meal_helps_a_plant_and_a_ripe_one_gives_its_harvest() {
        let _content = with_test_blocks();
        let mut s = sim("plugin_plant_bone_meal");
        let (id, _rx) = join(&mut s, [2.5, -60.0, 0.5]);
        s.players.get_mut(&id).unwrap().gamemode = 0;
        let slot = s.players[&id].inv.selected;
        s.players.get_mut(&id).unwrap().inv.set(slot, ItemStack::new(items::item_id("bone_meal").unwrap(), 9));
        let at = [0, -60, 0];
        s.set_block_flags(at, herb("0"), fl::ALL);
        for (count, age) in [(8, "1"), (7, "2"), (7, "2")] {
            s.use_item_on(id, 0, 0, -60, 0, 1, [0.5, 0.5, 0.5], false);
            assert_eq!((s.players[&id].inv.held().count, s.bs(at)), (count, herb(age)));
        }
        for (age, drops) in [("0", vec![(TEST_HERB, 1)]), ("1", vec![]), ("2", vec![(TEST_HERB, 1), ("flint_test:shard", 3)])] {
            s.set_block_flags(at, herb(age), fl::ALL);
            s.console_command("setblock 0 -60 0 minecraft:air destroy", false);
            let want: Vec<(String, u8)> = drops.into_iter().map(|(id, n)| (id.to_string(), n)).collect();
            assert_eq!(dropped(&mut s), want, "at age {age}");
        }
    }

    /// What stands in a place and in the one above it.
    fn two(s: &Sim, at: P) -> [u16; 2] {
        [s.bs(at), s.bs(rel(at, UP))]
    }

    /// The halves of the tall test plant.
    fn shrub() -> [u16; 2] {
        ["lower", "upper"].map(|half| st(TEST_SHRUB, &[("half", half)]))
    }

    /// One two blocks high is placed whole or not at all, comes off whole with one drop, whichever
    /// half goes first, and stands where its plugin says.
    #[test]
    fn a_tall_plant_is_one_plant() {
        let _content = with_test_blocks();
        let c = content::get().unwrap();
        let mut s = sim("plugin_tall_plant");
        assert_eq!(st(TEST_SHRUB, &[]), shrub()[0]);
        for half in shrub() {
            let info = registry().info(half);
            assert!(!behavior::solid(half) && info.hardness == 0.0 && info.dampening == 0 && !info.has(flag::REPLACEABLE) && !info.has(flag::RANDOM_TICKS));
        }
        let (id, _rx) = join(&mut s, [2.5, -60.0, 2.5]);
        s.players.get_mut(&id).unwrap().gamemode = 0;
        let slot = s.players[&id].inv.selected;
        s.players.get_mut(&id).unwrap().inv.set(slot, c.stack(c.item(TEST_SHRUB).unwrap(), 9));
        s.console_command("setblock 1 -61 0 minecraft:sand", false);
        s.console_command("setblock 2 -61 0 minecraft:stone", false);
        s.console_command("setblock 3 -59 0 minecraft:stone", false);
        for x in 0..4 {
            s.use_item_on(id, 0, x, -61, 0, 1, [0.5, 1.0, 0.5], false);
        }
        let stone = st("stone", &[]);
        assert_eq!([0, 1, 2, 3].map(|x| two(&s, [x, -60, 0])), [shrub(), shrub(), [0, 0], [0, stone]], "on grass, sand, stone, under a stone");
        assert_eq!(s.players[&id].inv.held().count, 7);

        // Its upper half dug, its ground taken, and the lower half dug in creative mode.
        let one = [(TEST_SHRUB.to_string(), 1)];
        s.dig(id, crate::game::Dig::Start, 0, -59, 0);
        assert_eq!((two(&s, [0, -60, 0]), dropped(&mut s)), ([0, 0], one.to_vec()));
        s.console_command("setblock 1 -61 0 minecraft:stone", false);
        assert_eq!((two(&s, [1, -60, 0]), dropped(&mut s)), ([0, 0], one.to_vec()));
        for (mode, y, falls) in [(0, -60, &one[..]), (1, -60, &[]), (1, -59, &[])] {
            s.players.get_mut(&id).unwrap().gamemode = mode;
            s.use_item_on(id, 0, 0, -61, 0, 1, [0.5, 1.0, 0.5], false);
            assert_eq!(two(&s, [0, -60, 0]), shrub());
            s.dig(id, crate::game::Dig::Start, 0, y, 0);
            assert_eq!((two(&s, [0, -60, 0]), dropped(&mut s)), ([0, 0], falls.to_vec()), "mode {mode}, at {y}");
        }
        // Whoever puts one half there by a command has half a plant, until something moves beside it.
        s.console_command(&format!("setblock 0 -60 0 {TEST_SHRUB}"), false);
        assert_eq!(two(&s, [0, -60, 0]), [shrub()[0], 0]);
    }

    /// Bone meal makes a small plant the tall one its plugin names, if there is room, and lets that
    /// one drop another; it is spent only where it does something.
    #[test]
    fn bone_meal_does_to_a_plant_what_its_plugin_says() {
        let _content = with_test_blocks();
        let mut s = sim("plugin_plant_fed");
        let (id, _rx) = join(&mut s, [2.5, -60.0, 2.5]);
        s.players.get_mut(&id).unwrap().gamemode = 0;
        let slot = s.players[&id].inv.selected;
        s.players.get_mut(&id).unwrap().inv.set(slot, ItemStack::new(items::item_id("bone_meal").unwrap(), 9));
        let sprout = st(TEST_SPROUT, &[]);
        assert!(registry().info(sprout).has(flag::REPLACEABLE));
        let at = [0, -60, 0];
        s.set_block_flags(at, sprout, fl::ALL);
        s.console_command("setblock 0 -59 0 minecraft:stone", false);
        let mut feed = |s: &mut Sim, y: i32| {
            s.use_item_on(id, 0, 0, y, 0, 1, [0.5, 0.5, 0.5], false);
            s.players[&id].inv.held().count
        };
        assert_eq!((feed(&mut s, -60), s.bs(at)), (9, sprout), "a stone above it");
        s.console_command("setblock 0 -59 0 minecraft:air", false);
        assert_eq!((feed(&mut s, -60), two(&s, at)), (8, shrub()));
        assert!(dropped(&mut s).is_empty());
        for (y, left) in [(-60, 7), (-59, 6)] {
            assert_eq!((feed(&mut s, y), two(&s, at)), (left, shrub()));
            assert_eq!(dropped(&mut s), [(TEST_SHRUB.to_string(), 1)]);
        }
    }

    /// The names of the blocks in a box, without air, each once.
    fn names_in(s: &Sim, from: P, to: P) -> std::collections::BTreeSet<&'static str> {
        let mut out = std::collections::BTreeSet::new();
        for y in from[1]..=to[1] {
            for z in from[2]..=to[2] {
                out.extend((from[0]..=to[0]).map(|x| registry().block_of(s.bs([x, y, z])).name));
            }
        }
        out.remove("air");
        out
    }

    fn sapling() -> u16 {
        st(TEST_SAPLING, &[])
    }

    /// Random ticks at one place, until something else than `was` is there: how many (200 when
    /// nothing changed).
    fn ticks_until_other(s: &mut Sim, at: P, was: u16) -> usize {
        (0..200)
            .find(|_| {
                s.random_tick(was, at);
                s.bs(at) != was
            })
            .map_or(200, |n| n + 1)
    }

    /// A sapling becomes one of the trees its plugin names, by itself, where it has light and
    /// room; bone meal helps in about half the cases.
    #[test]
    fn a_sapling_turns_into_a_tree() {
        let _content = with_test_blocks();
        let mut s = sim("plugin_sapling");
        assert!(registry().info(sapling()).has(flag::RANDOM_TICKS));
        s.set_block_flags([0, -60, 0], sapling(), fl::ALL);
        assert!(ticks_until_other(&mut s, [0, -60, 0], sapling()) < 200);
        assert_eq!(registry().block_of(s.bs([0, -60, 0])).name, "birch_log");
        assert!(names_in(&s, [-3, -59, -3], [3, -50, 3]).contains("birch_leaves"));

        // Under a roof there is no room for it, and in a box no light. It stays what it was.
        s.set_block_flags([20, -60, 0], sapling(), fl::ALL);
        s.set_block_flags([20, -58, 0], st("stone", &[]), fl::ALL);
        for d in 0..6 {
            s.set_block_flags(rel([40, -60, 0], d), st("stone", &[]), fl::ALL);
        }
        s.set_block_flags([40, -60, 0], sapling(), fl::CLIENTS | fl::KNOWN_SHAPE);
        s.run(2);
        for at in [[20, -60, 0], [40, -60, 0]] {
            assert_eq!((ticks_until_other(&mut s, at, sapling()), s.bs(at)), (200, sapling()), "at {at:?}");
        }

        let (id, _rx) = join(&mut s, [2.5, -60.0, 20.5]);
        s.players.get_mut(&id).unwrap().gamemode = 0;
        let slot = s.players[&id].inv.selected;
        s.players.get_mut(&id).unwrap().inv.set(slot, ItemStack::new(items::item_id("bone_meal").unwrap(), 64));
        let at = [0, -60, 20];
        s.set_block_flags(at, sapling(), fl::ALL);
        let mut used = 0;
        while s.bs(at) == sapling() && used < 60 {
            s.use_item_on(id, 0, at[0], at[1], at[2], 1, [0.5, 0.5, 0.5], false);
            used += 1;
        }
        assert_eq!((registry().block_of(s.bs(at)).name, s.players[&id].inv.held().count), ("birch_log", 64 - used));
        assert!(content::get().unwrap().block(TEST_SAPLING).is_some());
    }

    /// Four in a square become one large tree.
    #[test]
    fn four_saplings_turn_into_a_big_tree() {
        let _content = with_test_blocks();
        let mut s = sim("plugin_sapling_big");
        let four = [[0, -60, 0], [1, -60, 0], [0, -60, 1], [1, -60, 1]];
        for at in four {
            s.set_block_flags(at, sapling(), fl::ALL);
        }
        assert!(ticks_until_other(&mut s, four[3], sapling()) < 200);
        for at in four {
            for y in 0..10 {
                assert_eq!(registry().block_of(s.bs([at[0], at[1] + y, at[2]])).name, "spruce_log", "{y} above {at:?}");
            }
        }
    }

    /// A template is a tree too: with its middle where the sapling was, turned any way, and only
    /// where nothing is in its way.
    #[test]
    fn a_sapling_turns_into_a_template() {
        use crate::plugin as pl;
        let _content = with_test_blocks();
        let mut s = sim("plugin_sapling_template");
        let pos = |x: i32, y: i32, z: i32| pl::BlockPos { x, y, z, dimension: pl::Dimension::Overworld };
        // A trunk of three with an arm to one side, 3 x 3 blocks wide.
        let log = st("oak_log", &[("axis", "y")]);
        for y in -60..-57 {
            s.set_block_flags([31, y, 31], log, fl::ALL);
        }
        s.set_block_flags([32, -58, 31], st(TEST_LEAVES, &[("persistent", "true")]), fl::ALL);
        pl::Host::save_template(&mut *s, "gems", "tree", pos(30, -60, 30), pos(32, -58, 32), false).unwrap();
        fn tree(id: &'static str) -> &'static Sapling {
            Box::leak(Box::new(Sapling { trees: Box::leak(Box::new([(Tree::Template(id), 1)])), big: &[], one_in: 1, light: 0, bone_meal: true }))
        }
        let mut arms = std::collections::BTreeSet::new();
        // (So many that one way is never missed by chance.)
        for n in 0..100 {
            let at = [n % 5 * 6 - 12, -60 + n / 25 * 5, n / 5 % 5 * 6 - 12];
            s.set_block_flags(at, sapling(), fl::ALL);
            assert!(s.plugin_tree(tree("gems:tree"), sapling(), at), "at {at:?}");
            let up = |y: i32| [at[0], at[1] + y, at[2]];
            assert_eq!([0, 1, 2].map(|y| s.bs(up(y))), [log; 3]);
            let arm: Vec<u8> = (2..6).filter(|&d| s.bs(rel(up(2), d)) != 0).collect();
            assert_eq!(arm.len(), 1);
            arms.insert(arm[0]);
        }
        assert_eq!(arms.len(), 4, "turned every way");
        // Something is in its way, there is no such template: the sapling stays.
        let at = [8, -30, 8];
        s.set_block_flags(at, sapling(), fl::ALL);
        s.set_block_flags([8, -28, 8], st("glass", &[]), fl::ALL);
        assert!(!s.plugin_tree(tree("gems:tree"), sapling(), at) && !s.plugin_tree(tree("gems:none"), sapling(), at));
        assert_eq!((s.bs(at), s.bs([8, -29, 8])), (sapling(), 0));
    }

    fn leaves(persistent: &str) -> u16 {
        st(TEST_LEAVES, &[("persistent", persistent)])
    }

    /// Leaves hold on to a trunk six blocks away, through others, and go away without one.
    /// Those that stay for good, as a player's do, never look for it.
    #[test]
    fn leaves_go_away_without_a_trunk() {
        let _content = with_test_blocks();
        let mut s = sim("plugin_leaves");
        assert_eq!(["false", "true"].map(|v| registry().info(leaves(v)).has(flag::RANDOM_TICKS)), [true, false]);
        let tags = crate::data::items::tags();
        let is_in = |tag: &str, state: u16| tags.block(tag).unwrap().contains(registry().block_index(state));
        assert!(is_in("leaves", leaves("true")) && is_in("mineable/hoe", leaves("true")) && is_in("saplings", sapling()) && !is_in("leaves", sapling()));
        // To pistons, torches and mobs they are as the game's own are.
        assert_eq!((behavior::push(leaves("true")), behavior::push(sapling())), (behavior::Push::Destroy, behavior::Push::Destroy));
        assert!(!behavior::sturdy(leaves("true"), UP, behavior::Support::Full) && behavior::solid(leaves("true")) == behavior::solid(st("oak_leaves", &[])));
        // (A row of the game's own and the plugin's: 1 to 7 from the log.)
        let log = [0, -50, 0];
        let row = |x: i32| [x, -50, 0];
        s.set_block_flags(log, st("oak_log", &[("axis", "y")]), fl::ALL);
        for x in 1..8 {
            s.set_block_flags(row(x), leaves("false"), fl::ALL);
        }
        s.set_block_flags(row(2), st("oak_leaves", &[("distance", "2"), ("persistent", "false"), ("waterlogged", "false")]), fl::ALL);
        s.set_block_flags([0, -50, 9], leaves("true"), fl::ALL);
        let mut all = |s: &mut Sim| {
            for x in (1..8).filter(|&x| x != 2) {
                let state = s.bs(row(x));
                if state == leaves("false") {
                    s.random_tick(state, row(x));
                }
            }
            (1..8).map(|x| s.bs(row(x)) != 0).collect::<Vec<_>>()
        };
        assert_eq!(all(&mut s), [true, true, true, true, true, true, false], "the seventh is too far");
        s.set_block_flags(log, 0, fl::ALL);
        assert_eq!(all(&mut s), [false, true, false, false, false, false, false]);
        s.random_tick(leaves("true"), [0, -50, 9]);
        assert_eq!(s.bs([0, -50, 9]), leaves("true"));
        assert_eq!(dropped(&mut s), vec![("flint_test:shard".to_string(), 1); 6], "each dropped what it drops");
    }

    /// Put there by a player they stay for good. Shears and Silk Touch take them whole.
    #[test]
    fn leaves_are_placed_to_stay_and_cut_whole() {
        let _content = with_test_blocks();
        let c = content::get().unwrap();
        let mut s = sim("plugin_leaves_cut");
        let (id, _rx) = join(&mut s, [2.5, -60.0, 2.5]);
        s.players.get_mut(&id).unwrap().gamemode = 0;
        let hold = |s: &mut Sim, stack: ItemStack| {
            let inv = &mut s.players.get_mut(&id).unwrap().inv;
            inv.set(inv.selected, stack);
        };
        let at = [0, -60, 0];
        let mut touch = ItemStack::new(items::item_id("diamond_hoe").unwrap(), 1);
        let mut levels = crate::nbt::Compound::new();
        levels.insert("minecraft:silk_touch", crate::nbt::Tag::Int(1));
        touch.set_component("enchantments", crate::nbt::Tag::Compound(levels));
        for (tool, gives) in [
            (ItemStack::new(items::item_id("shears").unwrap(), 1), TEST_LEAVES),
            (touch, TEST_LEAVES),
            (ItemStack::new(items::item_id("diamond_hoe").unwrap(), 1), "flint_test:shard"),
        ] {
            hold(&mut s, c.stack(c.item(TEST_LEAVES).unwrap(), 1));
            s.use_item_on(id, 0, 0, -61, 0, 1, [0.5, 1.0, 0.5], false);
            assert_eq!(s.bs(at), leaves("true"));
            hold(&mut s, tool);
            s.destroy_block(id, 0, -60, 0);
            assert_eq!((s.bs(at), dropped(&mut s)), (0, vec![(gives.to_string(), 1)]));
        }
    }
}
