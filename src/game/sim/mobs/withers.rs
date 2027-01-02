//! What withers (`mob::kinds::wither`) do beyond their own body: the boss bar shown to
//! whoever is shown the wither (vanilla `ServerBossEvent` with `startSeenByPlayer` and
//! `stopSeenByPlayer`; the dragon's and a raid's have players of their own, see
//! `dragon_fight.rs` and `raids.rs`), and the rose where something it killed fell. How one
//! is built is in `golems.rs`.

use super::*;
use crate::game::command_out::{BossOp, CmdEvent};
use crate::game::mob::kinds::wither;
use crate::game::mob::types_gen::id as ty;
use crate::text::Text;

/// `BossBarColor.PURPLE`, `BossBarOverlay.PROGRESS` and `setDarkenScreen(true)`.
const PURPLE: u8 = 5;
const PLAIN: u8 = 0;
const DARKEN: u8 = 1;

/// One mob's bar: who sees it and what it shows.
pub(in crate::game::sim) struct Bar {
    uuid: Uuid,
    /// How it was shown when it came into the level, was given a name or was read last: with the colours
    /// of its team then, not with those of one it joined since (`WitherBoss.setCustomName`).
    pub name: Text,
    /// The custom name it had then.
    called: Option<Arc<crate::nbt::Tag>>,
    pub progress: f32,
    pub players: Vec<i32>,
}

impl Bar {
    fn event(&self, op: BossOp) -> Event {
        Event::Cmd(Arc::new(CmdEvent::BossBar { uuid: self.uuid, op }))
    }

    fn tell(&self, players: &super::levels::Players, apart: &Option<Box<super::apart::Apart>>, op: BossOp) {
        Sim::tell_wherever(players, apart, &self.players, self.event(op));
    }
}

impl Sim {
    /// `LivingEntity.createWitherRose`: a wither rose grows where a wither killed something,
    /// or lies there when it cannot grow (or mobs may not change blocks).
    pub(in crate::game::sim) fn wither_rose(&mut self, pos: [f64; 3]) {
        use crate::data::blocks::{flag, registry};
        let p = pos.map(|c| c.floor() as i32);
        if self.rules.bool("mob_griefing") && registry().info(self.world.get_block(p[0], p[1], p[2])).has(flag::AIR) {
            let rose = registry().block("wither_rose").map(|b| b.default);
            if let Some(rose) = rose.filter(|&r| crate::game::place::can_survive(&self.world, p[0], p[1], p[2], r)) {
                self.set_block(p[0], p[1], p[2], rose, true);
                return;
            }
        }
        if let Some(rose) = crate::data::items::item_id("wither_rose") {
            let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
            self.spawn_entity(pos, vel, Body::Item { stack: ItemStack::new(rose, 1), pickup_delay: 0 });
        }
    }

    /// A mob that has a boss bar joined the level.
    pub(super) fn boss_entered(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get(&id).filter(|m| m.ty == ty::WITHER) else { return };
        let bar = Bar { uuid: crate::game::ids::new_uuid(), name: self.mob_display_name(m), called: m.custom_name.clone(), progress: wither::progress(m), players: Vec::new() };
        self.mobs.bars.insert(id, bar);
    }

    /// A mob with a boss bar was given a name, or was read anew: its bar says what it is called now.
    pub(super) fn boss_named(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get(&id).filter(|_| self.mobs.bars.contains_key(&id)) else { return };
        let (name, called) = (self.mob_display_name(m), m.custom_name.clone());
        let Some(bar) = self.mobs.bars.get_mut(&id) else { return };
        bar.called = called;
        if bar.name != name {
            bar.name = name.clone();
            bar.tell(&self.players, &self.apart, BossOp::Name(name));
        }
    }

    /// The active level goes for good: its bars go from every screen.
    pub(in crate::game::sim) fn level_bars_go(&mut self) {
        for bar in std::mem::take(&mut self.mobs.bars).into_values() {
            bar.tell(&self.players, &self.apart, BossOp::Remove);
        }
        self.raid_bars_go();
    }

    /// Bring every bar up to date with its mob and with who is shown the mob. A bar whose
    /// mob is gone goes too. Runs at the end of `track_mobs`.
    pub(super) fn track_boss_bars(&mut self) {
        if self.mobs.bars.is_empty() {
            return;
        }
        let named: Vec<i32> = self.mobs.bars.iter().filter(|(id, bar)| self.mobs.list.get(id).is_some_and(|m| m.custom_name != bar.called)).map(|(&id, _)| id).collect();
        named.into_iter().for_each(|id| self.boss_named(id));
        let Mobs { bars, list, seen, .. } = &mut self.mobs;
        bars.retain(|id, bar| {
            let Some(m) = list.get(id) else {
                bar.tell(&self.players, &self.apart, BossOp::Remove);
                return false;
            };
            let progress = wither::progress(m);
            if bar.progress != progress {
                bar.progress = progress;
                bar.tell(&self.players, &self.apart, BossOp::Progress(progress));
            }
            let sees = |p: i32| seen.get(&p).is_some_and(|s| s.contains(id));
            if !bar.players.iter().all(|&p| sees(p)) {
                let (stay, gone): (Vec<i32>, Vec<i32>) = bar.players.iter().partition(|&&p| sees(p));
                Sim::tell_wherever(&self.players, &self.apart, &gone, bar.event(BossOp::Remove));
                bar.players = stay;
            }
            let mut new: Vec<i32> = self.players.keys().copied().filter(|&p| sees(p) && !bar.players.contains(&p)).collect();
            new.sort_unstable();
            for id in new {
                if let Some(p) = self.players.get(&id) {
                    p.send(bar.event(BossOp::Add { name: bar.name.clone(), progress: bar.progress, color: PURPLE, style: PLAIN, flags: DARKEN }));
                }
                bar.players.push(id);
            }
            true
        });
    }
}
