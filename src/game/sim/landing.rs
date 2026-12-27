//! Players coming down after a fall (`ServerPlayer.checkFallDamage` and `Block.fallOn`): the
//! harm, the dust and what those around hear. The faller's own client makes its own sounds.
//! Mobs do the same where they move (mob/motion.rs).

use super::gameevent::GameCtx;
use super::update::P;
use super::*;
use crate::data::blocks::{flag, registry};
use crate::game::combat::Footing;
use crate::game::command_out::CmdEvent;
use crate::game::gameevent::GameEvent;
use crate::game::mob::blocks::{Special, special};
use crate::game::mob::motion;
use crate::game::particle;

/// How far landings are heard.
const HEARD: f64 = 16.0;
/// The sound source `players`.
const PLAYERS: u8 = 7;
/// The attribute id of `fall_damage_multiplier`.
const FALL_DAMAGE_MULTIPLIER: u8 = 14;

impl Sim {
    /// A player stands on something again after falling `fell` blocks, the last of them from
    /// `last` (where Bedrock players hear it, as on Mojang's server).
    pub(super) fn player_lands(&mut self, id: i32, fell: f64, last: [f64; 3]) {
        let Some(p) = self.players.get(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let sneaking = p.env.sneaking;
        let safe = p.attr(super::attribute::SAFE_FALL_DISTANCE);
        let harmless = !p.survival_like() || p.fly_allowed;
        let (flying, width) = (p.is_flying(), p.width());
        let footing = p.footing();
        let (at, state) = self.player_on_pos(pos, width, footing);
        if let Some(p) = self.players.get_mut(&id)
            && std::mem::take(&mut p.smash_landing)
        {
            Self::smash_landed(p, at, state, fell);
        }
        if let Some((from, count)) = motion::landing_dust(state, at, pos, fell, safe) {
            self.landing_dust(state, from, count);
        }
        let on = special(state);
        match on {
            // `HoneyBlock.fallOn`.
            Special::Honey => {
                self.landing_sound(id, pos, "block.honey_block.slide", 1.0, 1.0);
                self.broadcast(Event::HoneyDrops { id, landed: true });
            }
            Special::PowderSnow if fell >= 4.0 => {
                self.landing_sound(id, pos, if fell < 7.0 { SMALL } else { BIG }, 1.0, 1.0);
                self.bedrock_landing(id, last, "land", state);
            }
            _ => {}
        }
        self.on_foot(id, |s| s.player_landed_on(id, at, fell));
        if let Some((far, modifier, kind)) = motion::fall_on(state, fell, sneaking) {
            let hurt = self.player_fell(id, far, modifier as f64, fell, kind, last);
            if hurt && on == Special::Honey {
                self.block_landing_sound(id, pos, state);
            }
            // (Next to nothing is not heard: the 0.086 blocks off the edge of a boat are silent
            // there, 0.1 are not, and a client's 0.1 is a little less.)
            if !hurt && fell >= 0.099 && !flying {
                // Mojang's Bedrock server: others hear every landing, the hard ones as a "fall"
                // (in creative too, where they do no harm).
                let hard =
                    harmless && self.players.get(&id).is_some_and(|p| ((far + 1.0e-6 - safe) * modifier as f64 * p.attr(FALL_DAMAGE_MULTIPLIER)).floor() > 0.0);
                self.bedrock_landing(id, last, if hard { "fall" } else { "land" }, state);
            }
        }
        // Sculk feels it.
        let (_, under) = self.player_support(pos, width, footing);
        self.game_event(GameEvent::HitGround, pos, GameCtx::by_block(Some(id), under));
    }

    /// `getOnPosLegacy` for a player on the ground at `pos`: the block it landed on.
    pub(super) fn player_on_pos(&self, pos: [f64; 3], width: f64, footing: Option<Footing>) -> (P, u16) {
        let (under, s) = self.player_support(pos, width, footing);
        // Something tall (a fence) is itself what one stands on.
        if matches!(special(s), Special::Fence | Special::Wall | Special::FenceGate) {
            return (under, s);
        }
        let p = [under[0], (pos[1] - 0.2_f32 as f64).floor() as i32, under[2]];
        (p, self.bs(p))
    }

    /// `Player.causeFallDamage`: a player lands after a fall, or what it rides does (not one
    /// who may fly). Says whether that hurt. `total`: the player's own fall distance, which words the death
    /// message. `heard`: where Bedrock players hear it.
    pub(in crate::game) fn player_fell(&mut self, id: i32, fell: f64, modifier: f64, total: f64, kind: DamageKind, heard: [f64; 3]) -> bool {
        let Some(p) = self.players.get_mut(&id).filter(|p| p.survival_like() && !p.fly_allowed) else { return false };
        // Falls of two blocks and more are counted.
        if fell >= 2.0 {
            p.stat_later(crate::game::stats::Stat::custom(crate::game::stats::custom::FALL_ONE_CM), (fell * 100.0).round() as i32);
        }
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        // `LivingEntity.causeFallDamage`: after a wind charge's push only the drop below
        // where it hit counts.
        let fell = match p.impulse_at {
            Some([_, y, _]) => {
                let f = fell.min(y - pos[1]);
                if f <= 0.0 || p.impulse_grace == 0 {
                    p.impulse_at = None;
                    p.impulse_grace = 0;
                }
                f
            }
            None => fell,
        };
        // `LivingEntity.calculateFallDamage`: rounded down, with the fall damage
        // multiplier attribute.
        let safe = p.attr(super::attribute::SAFE_FALL_DISTANCE);
        let dmg = ((fell + 1.0e-6 - safe) * modifier * p.attr(FALL_DAMAGE_MULTIPLIER)).floor();
        if dmg <= 0.0 {
            return false;
        }
        p.impulse_at = None;
        p.impulse_grace = 0;
        let (java, bedrock) = if dmg > 4.0 { (BIG, "fall.big") } else { (SMALL, "fall.small") };
        self.landing_sound(id, pos, java, 1.0, 1.0);
        self.bedrock_landing(id, heard, bedrock, 0);
        // `playBlockFallSound`: the thud of the block below.
        let state = self.bs([pos[0].floor() as i32, (pos[1] - 0.2_f32 as f64).floor() as i32, pos[2].floor() as i32]);
        self.block_landing_sound(id, pos, state);
        if !registry().info(state).has(flag::AIR) {
            self.bedrock_landing(id, heard, "fall", state);
        }
        if self.s.fall_damage {
            self.hurt(id, dmg as f32, kind, None, total);
        }
        true
    }

    /// The fall sound of the block `state`, for the Java players around but the faller.
    fn block_landing_sound(&self, id: i32, pos: [f64; 3], state: u16) {
        if let Some(b) = crate::data::sounds::block_sounds(state).filter(|b| !b.fall.is_empty() && !registry().info(state).has(flag::AIR)) {
            self.landing_sound(id, pos, b.fall, b.volume * 0.5, b.pitch * 0.75);
        }
    }

    /// `Player.playSound`: for the Java players around but the faller.
    pub(super) fn landing_sound(&self, id: i32, pos: [f64; 3], java: &'static str, volume: f32, pitch: f32) {
        self.broadcast_near_except(
            Some(id),
            pos,
            crate::game::enchant_fx::sound_reach(java, volume),
            Event::MobSound { java, bedrock: "", pos, volume, pitch, source: PLAYERS, entity: "minecraft:player", baby: false, block: 0 },
        );
    }

    /// What the Bedrock players around hear, but for the faller (BDS 1.26.71).
    fn bedrock_landing(&self, id: i32, pos: [f64; 3], name: &'static str, block: u16) {
        self.broadcast_near_except(Some(id), pos, HEARD, Event::PlayerBlockSound { id, pos, name, block });
    }

    /// `LivingEntity.checkFallDamage`: the dust a hard landing raises. Java only: Bedrock is
    /// sent an actor event for mobs and nothing for players.
    pub(super) fn landing_dust(&self, state: u16, pos: [f64; 3], count: i32) {
        self.broadcast_near(
            pos,
            32.0,
            Event::Cmd(Arc::new(CmdEvent::Particle { particle: particle::of_block(state), force: false, pos, delta: [0.0; 3], speed: 0.15, count })),
        );
    }
}

const SMALL: &str = "entity.player.small_fall";
const BIG: &str = "entity.player.big_fall";
