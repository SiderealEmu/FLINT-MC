//! What Bedrock games say while their player eats or drinks. They click in the air when it begins,
//! and once more when they think that all is eaten up; whoever goes on holding the button begins the
//! next one with a third click. The server counts the ticks itself, and is a little sooner or later
//! than the game, as the line has it: the second click may come before it finds the meal over, or
//! after. In neither case does it begin another meal: that would keep the first from ever ending, or
//! eat up a second one that nobody asked for (and plugins would hear of a use that there was not).
//! Mojang's server passes over clicks during a meal too (`seconds` in tools/bedrock_diff).

use super::*;

/// How much of that is still to come.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Meal {
    #[default]
    Quiet,
    /// Their game says that the one begun in this tick is eaten up, and we do not find so yet.
    Over(u64),
    /// And it has begun the next.
    Next(u64),
    /// We found it eaten up: until this tick their game may still say so.
    Due(u64),
}

/// How long a Bedrock game takes over anything, and how late its word may be.
const THEIR_TICKS: u64 = 32;
const LATE: u64 = 10;

impl Sim {
    /// A click in the air: whether it only says that a meal is over, or belongs to the next.
    pub(super) fn meal_click(&mut self, id: i32, hand: u8) -> bool {
        let tick = self.tick;
        let Some(p) = self.players.get_mut(&id).filter(|p| p.snap.edition == Edition::Bedrock) else { return false };
        let said = std::mem::take(&mut p.meal);
        let Some(u) = p.using.as_ref() else { return matches!(said, Meal::Due(until) if tick <= until) };
        let stack = if u.hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        if u.hand != hand || stack.id != u.item || stack.consume_ticks().is_none() {
            return false;
        }
        p.meal = if said == Meal::Over(u.start) || said == Meal::Next(u.start) { Meal::Next(u.start) } else { Meal::Over(u.start) };
        true
    }

    /// They let go of the button: whether that was after their game had found the meal over, which
    /// then ends as it should.
    pub(super) fn meal_let_go(&mut self, id: i32) -> bool {
        let Some(p) = self.players.get_mut(&id) else { return false };
        let Some(start) = p.using.as_ref().map(|u| u.start) else { return false };
        if p.meal == Meal::Next(start) {
            p.meal = Meal::Over(start);
        }
        p.meal == Meal::Over(start)
    }

    /// The meal begun in the tick `start` is over, as we count.
    pub(super) fn meal_over(&mut self, id: i32, hand: u8, start: u64) {
        let tick = self.tick;
        let Some(p) = self.players.get_mut(&id).filter(|p| p.snap.edition == Edition::Bedrock) else { return };
        match std::mem::take(&mut p.meal) {
            Meal::Over(s) if s == start => {}
            Meal::Next(s) if s == start => self.use_item(id, hand),
            _ => p.meal = Meal::Due(tick.max(start + THEIR_TICKS) + LATE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::environment_tests::join;
    use super::super::redstone_tests::{TestSim, sim};
    use super::*;

    /// Somebody hungry with five slices of melon, who began to eat one.
    fn eats(edition: Edition) -> (TestSim, i32) {
        static SO_FAR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let mut s = sim(&format!("meals-{}", SO_FAR.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let (id, _rx) = join(&mut s, [8.5, -60.0, 8.5]);
        let p = s.players.get_mut(&id).unwrap();
        p.snap.edition = edition;
        p.food = 4;
        p.inv.set(0, ItemStack::new(crate::data::items::item_id("melon_slice").unwrap(), 5));
        click(&mut s, id);
        (s, id)
    }

    fn click(s: &mut TestSim, id: i32) {
        s.handle(ToGame::UseItem { id, hand: 0, seq: 0 });
    }

    fn after(s: &mut TestSim, id: i32, ticks: u32) -> u8 {
        for _ in 0..ticks {
            s.run_tick();
        }
        s.players.get(&id).unwrap().inv.slots[0].count
    }

    #[test]
    fn a_meal_ends_once_however_late_their_game_says_so() {
        for (before, later) in [(24, 0), (31, 0), (32, 1), (33, 1), (40, 1)] {
            let (mut s, id) = eats(Edition::Bedrock);
            assert_eq!(after(&mut s, id, before), 5 - later, "{before} ticks");
            click(&mut s, id);
            assert_eq!(after(&mut s, id, 36 + 32 - before), 4, "said after {before} ticks");
            assert!(s.players.get(&id).unwrap().using.is_none(), "said after {before} ticks");
        }
    }

    #[test]
    fn who_holds_the_button_eats_on() {
        // Their game says that it is over, and begins the next, sooner or later than we do.
        for before in [30, 36] {
            let (mut s, id) = eats(Edition::Bedrock);
            after(&mut s, id, before);
            click(&mut s, id);
            click(&mut s, id);
            assert_eq!(after(&mut s, id, 70 - before), 3, "after {before} ticks");
        }
        // One who lets go of it again does not.
        let (mut s, id) = eats(Edition::Bedrock);
        after(&mut s, id, 30);
        click(&mut s, id);
        click(&mut s, id);
        s.handle(ToGame::ReleaseUse { id });
        assert_eq!(after(&mut s, id, 80), 4);
        // Who lets go in the middle has eaten nothing, and may begin anew.
        let (mut s, id) = eats(Edition::Bedrock);
        after(&mut s, id, 20);
        s.handle(ToGame::ReleaseUse { id });
        assert_eq!(after(&mut s, id, 20), 5);
        click(&mut s, id);
        assert_eq!(after(&mut s, id, 34), 4);
    }

    #[test]
    fn a_java_game_only_ever_begins() {
        let (mut s, id) = eats(Edition::Java);
        assert_eq!(after(&mut s, id, 34), 4);
        click(&mut s, id);
        assert_eq!(after(&mut s, id, 34), 3);
    }
}
