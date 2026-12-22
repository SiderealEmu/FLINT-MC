//! Blocks of plugins that grow by themselves (`custom-block.growth`): crops, and anything
//! else that goes through the values of one of its properties at random ticks and with bone
//! meal. What a plant stands on is `data::blocks::stands_on`, asked wherever vanilla asks
//! whether a plant survives.

use super::update::*;
use super::*;
use crate::data::blocks::{self, Growth, Look, registry};

impl Sim {
    /// The random tick of a plugin block that grows. False when it is no such block.
    pub(super) fn plugin_random_tick(&mut self, state: u16, p: P) -> bool {
        let Some(g) = blocks::growth_of(state) else { return false };
        if fastrand::u32(0..g.one_in) == 0 && self.light_to_grow(g, state, p) {
            self.plugin_grow(state, p, 1);
        }
        true
    }

    /// The light a block grows in is the light where it is, and above it for a solid one, which
    /// is dark inside.
    fn light_to_grow(&self, g: &Growth, state: u16, p: P) -> bool {
        let solid = blocks::custom(registry().block_of(state).name).is_some_and(|c| c.look == Look::Solid);
        g.light == 0 || self.raw_brightness(if solid { rel(p, UP) } else { p }) >= g.light as i32
    }

    fn plugin_grow(&mut self, state: u16, p: P, steps: usize) {
        if let Some(next) = blocks::grown(state, steps) {
            self.set_block_flags(p, next, fl::CLIENTS);
        }
    }

    /// Whether bone meal helps the plugin block: it grows with it, and has not grown up yet.
    pub(super) fn plugin_bonemeal_valid(&self, state: u16) -> bool {
        blocks::growth_of(state).is_some_and(|g| g.bone_meal) && blocks::grown(state, 1).is_some()
    }

    /// Bone meal on it: as much of the way as wheat goes, which has 7 steps and takes 2 to 5 of
    /// them. False when it is no plugin block that grows.
    pub(super) fn plugin_perform_bonemeal(&mut self, state: u16, p: P) -> bool {
        let Some(all) = blocks::steps_to_grow(state) else { return false };
        let wheat = fastrand::usize(2..6);
        self.plugin_grow(state, p, ((all * wheat * 2 + 7) / 14).max(1));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::environment_tests::join;
    use super::super::redstone_tests::{sim, st};
    use super::*;
    use crate::data::behavior;
    use crate::data::blocks::{TEST_CRATE, TEST_HERB, flag};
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
}
