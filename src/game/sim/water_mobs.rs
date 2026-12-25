//! What water mobs do beyond their own tick: an elder guardian's curse, a dolphin's search
//! for a wreck, mobs poured out of buckets, and particles mobs send.

use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::effect::{Effect, MINING_FATIGUE, REGENERATION};
use crate::game::mob::kinds::{bucket, dolphin};
use crate::game::mob::track::MobUpdate;
use crate::game::mob::view::Region;
use crate::game::mob::{self, Mob, SpawnReason};
use crate::game::physics::Aabb;
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::structure::locate;

impl Sim {
    /// `ServerLevel.sendParticles` for the players within 32 blocks; `item` is what an `item`
    /// particle shows ("" for others).
    pub(super) fn mob_particles(&mut self, name: &str, item: &str, pos: [f64; 3], delta: [f32; 3], speed: f32, count: i32) {
        let mut options = Compound::new();
        if !item.is_empty() {
            options.insert("item", Tag::String(format!("minecraft:{item}")));
        }
        if let Some(ty) = particle::by_name(&format!("minecraft:{name}"))
            && let Ok(p) = particle::parse(ty, Some(&options))
        {
            let ev = Event::Cmd(Arc::new(CmdEvent::Particle { particle: p, force: false, pos, delta, speed, count }));
            // (Bedrock clients make a squid's ink themselves: `Action::ActorEvent`.)
            if name.ends_with("squid_ink") {
                self.broadcast_near_java(pos, 32.0, ev);
            } else {
                self.broadcast_near(pos, 32.0, ev);
            }
        }
    }

    /// The flake that comes off whoever moves in powder snow (`PowderSnowBlock.entityInside`).
    pub(super) fn snowflake(&self, pos: [f64; 3]) {
        let drift = || (fastrand::f32() * 2.0 - 1.0) * 0.083333336;
        self.drifting("snowflake", pos, [0.0; 3], [drift(), 0.05, drift()], 1, 1);
    }

    /// `Entity.sendBubbleColumnParticles`: over the top of a bubble column.
    pub(super) fn bubble_burst(&self, p: [i32; 3]) {
        for _ in 0..2 {
            let at = || [p[0] as f64 + fastrand::f64(), p[1] as f64 + 1.0, p[2] as f64 + fastrand::f64()];
            self.drifting("splash", at(), [0.0; 3], [1.0; 3], 0, 1);
            self.drifting("bubble", at(), [0.0, 0.01, 0.0], [0.2; 3], 0, 1);
        }
    }

    /// One particle that stays where it is, for Java players only (Bedrock's get a level or actor
    /// event for the same thing).
    pub(super) fn java_speck(&self, name: &str, pos: [f64; 3]) {
        self.drifting(name, pos, [0.0; 3], [0.0; 3], 0, 1);
    }

    /// What rises from a brown mooshroom that is given a flower (`MushroomCow.mobInteract`).
    pub(super) fn mooshroom_puff(&self, name: &str, pos: [f64; 3], count: i32) {
        const ALTERNATIVE_WITH_SPEED: u8 = 2;
        self.drifting(name, pos, [0.5, 0.0, 0.5], [0.0, 0.2, 0.0], ALTERNATIVE_WITH_SPEED, count);
    }

    /// Particles with a speed along each axis (`CmdEvent::Drifting`).
    fn drifting(&self, name: &str, pos: [f64; 3], spread: [f32; 3], speed: [f32; 3], random: u8, count: i32) {
        if let Some(particle) = particle::by_name(&format!("minecraft:{name}")).and_then(|ty| particle::parse(ty, None).ok()) {
            self.broadcast_near(pos, 32.0, Event::Cmd(Arc::new(CmdEvent::Drifting { particle, pos, spread, speed, random, count })));
        }
    }

    /// An enderman's way from one place to the next, as Mojang's Bedrock server tells it
    /// (BDS 1.26.71).
    pub(super) fn teleport_trail(&self, from: [f64; 3], to: [f64; 3]) {
        const TELEPORT_TRAIL: i32 = 2023;
        let mut tag = Compound::new();
        tag.insert("Count", Tag::Int(128));
        tag.insert("DirScale", Tag::Float(0.2));
        for (name, v) in ["Startx", "Starty", "Startz", "Endx", "Endy", "Endz"].into_iter().zip(from.into_iter().chain(to)) {
            tag.insert(name, Tag::Float(v as f32));
        }
        tag.insert("Variationx", Tag::Float(0.6));
        tag.insert("Variationy", Tag::Float(2.9));
        self.broadcast_near(from, 64.0, Event::BedrockLevelEventNbt { pos: from, id: TELEPORT_TRAIL, body: super::gameevent::bedrock_nbt_body(&tag) });
    }

    /// `MobEffectUtil.addEffectToPlayersAround` for an elder guardian: Mining Fatigue III for
    /// five minutes to every player within 50 blocks whose own has less than a minute to go.
    /// Those players see and hear its face.
    pub(super) fn elder_curse(&mut self, at: [f64; 3], silent: bool) {
        let mut ids: Vec<i32> = self
            .players
            .values()
            .filter(|p| matches!(p.gamemode, 0 | 2) && p.alive())
            .filter(|p| {
                let (dx, dy, dz) = (p.snap.pos.x - at[0], p.snap.pos.y - at[1], p.snap.pos.z - at[2]);
                dx * dx + dy * dy + dz * dz < 50.0 * 50.0
            })
            .filter(|p| p.effects.iter().find(|e| e.id == MINING_FATIGUE).is_none_or(|e| e.amplifier < 2 || (!e.infinite() && e.duration <= 1199)))
            .map(|p| p.snap.id)
            .collect();
        ids.sort_unstable();
        for id in ids {
            self.add_effect(id, Effect::new(MINING_FATIGUE, 6000, 2));
            if let Some(p) = self.players.get(&id) {
                p.send(Event::GameEvent { event: 10, value: if silent { 0.0 } else { 1.0 } });
            }
        }
    }

    /// `Axolotl.applySupportingEffects` for the player whose blow killed `target`, if they are
    /// within 20 blocks of the axolotl: five more seconds of Regeneration (two minutes at
    /// most), and Mining Fatigue is gone.
    pub(super) fn axolotl_support(&mut self, id: i32, target: i32) {
        let Some(killer) = self.mobs.list.get(&target).and_then(|t| t.last_damage.as_ref()).and_then(|d| d.attacker) else { return };
        let now = self.world.game_time();
        let (Some(m), Some(p)) = (self.mobs.list.get(&id), self.players.get(&killer)) else { return };
        if p.gamemode == 3 || !super::mobs::player_ent(p, now).bb.intersects(&m.bb().inflate(20.0, 20.0, 20.0)) {
            return;
        }
        let had = p.effects.iter().find(|e| e.id == REGENERATION);
        if had.is_none_or(|e| !e.infinite() && e.duration <= 2399) {
            let before = had.map_or(0, |e| e.duration);
            self.add_effect(killer, Effect::new(REGENERATION, (100 + before).min(2400), 0));
        }
        self.remove_effect(killer, MINING_FATIGUE);
    }

    /// `DolphinSwimToTreasureGoal.start`: the nearest `#dolphin_located` structure within 50
    /// chunks. It reaches far beyond the dolphin's surroundings (docs/multicore-ticking.md).
    pub(super) fn dolphin_treasure(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get(&id) else { return };
        let from = m.block_pos();
        let world = self.world.clone();
        let found = world.structure_generator().filter(|_| world.generates_structures()).and_then(|g| {
            let wanted = crate::world::worldgen::structure::named(&serde_json::json!("#dolphin_located"));
            locate::find_nearest(g, &wanted, from, 50, &mut |_, _| true).map(|(at, _)| at)
        });
        if let Some(m) = self.mobs.list.get_mut(&id) {
            dolphin::treasure_found(m, found);
        }
        if found.is_some() {
            self.broadcast(Event::MobUpdates(vec![MobUpdate::Event { id, event: 38 }].into()));
        }
    }

    /// `MobBucketItem.checkExtraContent`: the mob in a bucket comes out at a block, as it
    /// went in (`EntityType.create` moved down onto what is in the block).
    pub(super) fn pour_out_mob(&mut self, name: &str, bucket: &ItemStack, p: [i32; 3], user: Option<i32>) {
        let Some(ty) = mob::types::by_name(name) else { return };
        let t = mob::types::get(ty);
        let at = [p[0] as f64 + 0.5, physics::settled_y(&self.world, p, t.width as f64, t.height as f64, false), p[2] as f64 + 0.5];
        let id = self.alloc_id();
        let mut m = Mob::new(ty, id, at, SpawnReason::Bucket);
        m.yaw = mob::wrap_degrees(fastrand::f32() * 360.0);
        m.head_yaw = m.yaw;
        m.body_yaw = m.yaw;
        let env = self.mob_env();
        let scene = self.scene_now();
        let world = self.world.clone();
        let region = Region::new(&world);
        let mut out = Vec::new();
        let mut cx = env.cx(&region, &scene, &mut out);
        let b = m.b;
        b.finalize_spawn(&mut m, &mut cx, &mut mob::spawn::Group::default());
        bucket::pour_out(&mut m, bucket);
        mob::tick::play_ambient_sound(&mut m, &mut cx);
        // (Bedrock's says no more than "spawn".)
        for a in &mut out {
            if let mob::Action::Sound { bedrock: b @ "ambient", .. } = a {
                *b = "";
            }
        }
        self.add_mob(m);
        drop(scene);
        self.run_mob_actions(&env, &region, out);
        // (BDS 1.26.71: a cube that a dispenser lets go is not heard, a fish is.)
        if user.is_some() || name != "sulfur_cube" {
            self.spawn_heard(id);
        }
        self.game_event_at(GameEvent::EntityPlace, p, GameCtx::maybe(user));
    }
}
