//! The sounds of a player being hurt and dying. A Java client makes them for its own player;
//! everyone else gets them from the server (`Player.playSound` leaves the player out). Bedrock
//! clients make them on their own when they are told of the hit.

use super::*;

/// `SoundSource.PLAYERS`.
const PLAYERS: u8 = 7;
/// How far these sounds carry.
const RANGE: f64 = 16.0;

impl Sim {
    /// `LivingEntity.playHurtSound` (or the death's) and `playSecondaryHurtSound`.
    pub(super) fn player_hurt_sound(&self, id: i32, kind: DamageKind, dies: bool) {
        let Some(p) = self.players.get(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let java = match kind {
            _ if dies => "entity.player.death",
            DamageKind::Drown => "entity.player.hurt_drown",
            DamageKind::Freeze => "entity.player.hurt_freeze",
            DamageKind::SweetBerryBush => "entity.player.hurt_sweet_berry_bush",
            k if k.is_fire() => "entity.player.hurt_on_fire",
            _ => "entity.player.hurt",
        };
        let sound = |java| Event::MobSound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0, source: PLAYERS, entity: "minecraft:player", baby: false, block: 0 };
        self.broadcast_near_except(Some(id), pos, RANGE, sound(java));
        if kind == DamageKind::Thorns {
            self.broadcast_near(pos, RANGE, sound("enchant.thorns.hit"));
        }
    }

    /// Every fifth level, for everyone around and the player (see `Player::give_levels`).
    /// Mojang's Bedrock server says how loud in the extra number, and plays it from the
    /// player's middle.
    pub(super) fn level_up_sound(&self, pos: [f64; 3], volume: f32) {
        self.broadcast_near(pos, RANGE, Event::MobSound { java: "entity.player.levelup", bedrock: "", pos, volume, pitch: 1.0, source: PLAYERS, entity: "minecraft:player", baby: false, block: 0 });
        let extra = (volume as f64 * 0xff_ffff as f64) as i32;
        self.broadcast_near(pos, RANGE, Event::LevelSound { pos: [pos[0], pos[1] + 0.9, pos[2]], name: "levelup", extra, state: 0, entity: "" });
    }
}
