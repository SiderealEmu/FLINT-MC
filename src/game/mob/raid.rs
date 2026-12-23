//! What mobs know of the raids in their level (vanilla `Raid`, as raiders and villagers
//! read it). The simulation keeps the raids (`sim/raids.rs`) and puts a picture of each in
//! the tick's scene; mobs change them only through actions (joining one, a captain picking
//! up the banner).

use super::Difficulty;

/// `Raid.RaidStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Ongoing,
    Victory,
    Loss,
    Stopped,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Ongoing => "ongoing",
            Status::Victory => "victory",
            Status::Loss => "loss",
            Status::Stopped => "stopped",
        }
    }
    pub fn by_name(s: &str) -> Option<Status> {
        Some(match s {
            "ongoing" => Status::Ongoing,
            "victory" => Status::Victory,
            "loss" => Status::Loss,
            "stopped" => Status::Stopped,
            _ => return None,
        })
    }
}

/// `VALID_RAID_RADIUS_SQR`: a raid reaches 96 blocks from its centre (`getRaidAt`).
pub const VALID_RAID_RADIUS_SQR: f64 = 9216.0;
/// `MAX_NO_ACTION_TIME`: a raider idle longer than this may not join a raid.
pub const MAX_NO_ACTION_TIME: i32 = 2400;

/// A raid as mobs see it this tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaidInfo {
    pub id: i32,
    pub center: [i32; 3],
    /// `isActive`: its centre's chunk is loaded.
    pub active: bool,
    pub status: Status,
    pub groups_spawned: i32,
    /// `isBetweenWaves`.
    pub between_waves: bool,
    pub omen_level: i32,
    /// `numGroups`: the waves it has (by the difficulty when it began).
    pub groups: i32,
    /// The leader of each wave that has one: (wave, mob id).
    pub leaders: Vec<(i32, i32)>,
}

impl RaidInfo {
    /// `isOver`: won or lost (a stopped raid is neither).
    pub fn is_over(&self) -> bool {
        matches!(self.status, Status::Victory | Status::Loss)
    }
    pub fn is_victory(&self) -> bool {
        self.status == Status::Victory
    }
    pub fn is_loss(&self) -> bool {
        self.status == Status::Loss
    }
    pub fn is_stopped(&self) -> bool {
        self.status == Status::Stopped
    }
    /// `hasFirstWaveSpawned`.
    pub fn has_first_wave_spawned(&self) -> bool {
        self.groups_spawned > 0
    }
    /// `getLeader(wave)`.
    pub fn leader(&self, wave: i32) -> Option<i32> {
        self.leaders.iter().find(|l| l.0 == wave).map(|l| l.1)
    }
    /// `getEnchantOdds`: how likely a raider's weapon comes enchanted, by the omen level.
    pub fn enchant_odds(&self) -> f32 {
        enchant_odds(self.omen_level)
    }
}

/// `Raid.getEnchantOdds`.
pub fn enchant_odds(omen_level: i32) -> f32 {
    match omen_level {
        2 => 0.1,
        3 => 0.25,
        4 => 0.5,
        5 => 0.75,
        _ => 0.0,
    }
}

/// `Raid.getNumGroups`: the waves of a raid that begins at a difficulty.
pub fn num_groups(d: Difficulty) -> i32 {
    match d {
        Difficulty::Peaceful => 0,
        Difficulty::Easy => 3,
        Difficulty::Normal => 5,
        Difficulty::Hard => 7,
    }
}

/// `BlockPos.distSqr`.
pub fn dist_sqr(a: [i32; 3], b: [i32; 3]) -> f64 {
    (0..3).map(|i| ((a[i] - b[i]) as f64).powi(2)).sum()
}

/// `Raids.getNearbyRaid(pos, 9216)` (`ServerLevel.getRaidAt`): the nearest active raid
/// whose centre is within 96 blocks; of equal distances the first.
pub fn raid_at(raids: &[RaidInfo], pos: [i32; 3]) -> Option<&RaidInfo> {
    let mut best = None;
    let mut best_d = VALID_RAID_RADIUS_SQR;
    for r in raids {
        let d = dist_sqr(r.center, pos);
        if r.active && d < best_d {
            best = Some(r);
            best_d = d;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_active_raid_within_96_blocks() {
        let r = |id, center: [i32; 3], active| RaidInfo { id, center, active, ..Default::default() };
        let raids = vec![r(1, [0, 64, 0], true), r(2, [50, 64, 0], true), r(3, [20, 64, 0], false)];
        assert_eq!(raid_at(&raids, [30, 64, 0]).map(|r| r.id), Some(2));
        assert_eq!(raid_at(&raids, [10, 64, 0]).map(|r| r.id), Some(1));
        assert_eq!(raid_at(&raids, [0, 64, 96]).map(|r| r.id), None, "96 blocks is out (the distance must be below)");
        assert_eq!(raid_at(&raids, [0, 64, 95]).map(|r| r.id), Some(1));
        assert_eq!(num_groups(Difficulty::Hard), 7);
        assert_eq!(enchant_odds(5), 0.75);
        assert_eq!(Status::by_name(Status::Loss.name()), Some(Status::Loss));
    }
}
