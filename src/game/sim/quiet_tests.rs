//! What was foreseen of players to whom nothing happens (quiet.rs) against what their ordinary turn comes to: in
//! every second tick of every test.

use super::player_meets::ByX;
use super::*;
use crate::game::post::sent_here;

thread_local! {
    /// How many turns were foreseen.
    static SEEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// What a quiet turn would have left.
pub(super) struct Foreseen {
    left: String,
    sent: u64,
    edits: u64,
    mobs: super::moblist::Mark,
}

/// All there is to know of a player. (A new field has to be thought of here, and in `Round::foresee`.)
fn all_of(p: &Player) -> String {
    let Player { snap, listed: _, place, tx: _, placed: _, placed_facing: _, stale_moves, has_pack, has_look, moved, move_tick, nook: _, tracker, doing_told, inv, menu: _, book: _, limited_crafting, window, ender, ender_version, gamemode, team, previous_gamemode, last_death, health, absorption, food, saturation, exhaustion, food_timer, fall_distance, fell, smash_landing, boots, fx, spear, vehicle, mount_news, boarding_cooldown, ride_keys, ride_stick, server_steers, root_vehicle, pearls, impulse_at, impulse_grace, maps_due, dead, death_ticks, hurt_time, invulnerable, rest_after_hurt, last_hurt, last_damage, hurt_by, hurt_by_player, hurt_mob, combat, spawn_protection, sprinting, stance, stance_shown, fall_flying, fall_fly_ticks, dig, dug, late_dig, answered: _, main_did, resting, using, meal, attack_ticker, swinging, struck, missed, melee, last_held, xp_level, xp_progress, xp_total, score, skin_parts, left_handed, text_filter, xp_delay, guess, health_dirty, xp_dirty, ack, post_effects_dirty, level_up_age, level_up, level_told, effects, effects_dirty, flags_again, effects_again, attrs, worn, attr_values, bonuses, scale_now, attrs_sent, attrs_changed, attrs_used, age, view, chunk_radius, sees, env, shoulder, shoulder_since, flying, portal, sleep, warden, stats, stats_later, newcomer, scores_seen, scores_of_dead, turn_ended, counted, carried, wear_later, began, wear_asks, wear_asked, broke_later, emit, touch, fly_allowed, fly_speed, held_still, flat, lid, in_scene, tape: _, area, watching, hidden, out_of_view_of, wears, unnoticed_by, kicked, language, played_on, has_menu, cannot_see, carried_over, told_anew, mirages, seas, storm_leaves, at_mirage, lights, drawings: _, mod_channels, own_time, own_clocks, own_weather, sky: _, own_view, zoom, name_tag, ping, guard: _, extra, all_ears: _ } = p;
    [
        format!("snap {snap:?}"),
        format!("place {place:?}"),
        format!("stale_moves {stale_moves:?}"),
        format!("has_pack {has_pack:?}"),
        format!("has_look {has_look:?}"),
        format!("moved {moved:?}"),
        format!("move_tick {move_tick:?}"),
        format!("tracker {tracker:?}"),
        format!("doing_told {doing_told:?}"),
        format!("inv {inv:?}"),
        format!("limited_crafting {limited_crafting:?}"),
        format!("window {window:?}"),
        format!("ender {ender:?}"),
        format!("ender_version {ender_version:?}"),
        format!("gamemode {gamemode:?}"),
        format!("team {team:?}"),
        format!("previous_gamemode {previous_gamemode:?}"),
        format!("last_death {last_death:?}"),
        format!("health {health:?}"),
        format!("absorption {absorption:?}"),
        format!("food {food:?}"),
        format!("saturation {saturation:?}"),
        format!("exhaustion {exhaustion:?}"),
        format!("food_timer {food_timer:?}"),
        format!("fall_distance {fall_distance:?}"),
        format!("fell {fell:?}"),
        format!("smash_landing {smash_landing:?}"),
        format!("boots {boots:?}"),
        format!("fx {fx:?}"),
        format!("spear {spear:?}"),
        format!("vehicle {vehicle:?}"),
        format!("mount_news {mount_news:?}"),
        format!("boarding_cooldown {boarding_cooldown:?}"),
        format!("ride_keys {ride_keys:?}"),
        format!("ride_stick {ride_stick:?}"),
        format!("server_steers {server_steers:?}"),
        format!("root_vehicle {root_vehicle:?}"),
        format!("pearls {pearls:?}"),
        format!("impulse_at {impulse_at:?}"),
        format!("impulse_grace {impulse_grace:?}"),
        format!("maps_due {maps_due:?}"),
        format!("dead {dead:?}"),
        format!("death_ticks {death_ticks:?}"),
        format!("hurt_time {hurt_time:?}"),
        format!("invulnerable {invulnerable:?}"),
        format!("rest_after_hurt {rest_after_hurt:?}"),
        format!("last_hurt {last_hurt:?}"),
        format!("last_damage {last_damage:?}"),
        format!("hurt_by {hurt_by:?}"),
        format!("hurt_by_player {hurt_by_player:?}"),
        format!("hurt_mob {hurt_mob:?}"),
        format!("combat {combat:?}"),
        format!("spawn_protection {spawn_protection:?}"),
        format!("sprinting {sprinting:?}"),
        format!("stance {stance:?}"),
        format!("stance_shown {stance_shown:?}"),
        format!("fall_flying {fall_flying:?}"),
        format!("fall_fly_ticks {fall_fly_ticks:?}"),
        format!("dig {dig:?}"),
        format!("dug {dug:?}"),
        format!("late_dig {late_dig:?}"),
        format!("main_did {main_did:?}"),
        format!("resting {resting:?}"),
        format!("using {using:?}"),
        format!("meal {meal:?}"),
        format!("attack_ticker {attack_ticker:?}"),
        format!("swinging {swinging:?}"),
        format!("struck {struck:?}"),
        format!("missed {missed:?}"),
        format!("melee {melee:?}"),
        format!("last_held {last_held:?}"),
        format!("xp_level {xp_level:?}"),
        format!("xp_progress {xp_progress:?}"),
        format!("xp_total {xp_total:?}"),
        format!("score {score:?}"),
        format!("skin_parts {skin_parts:?}"),
        format!("left_handed {left_handed:?}"),
        format!("text_filter {text_filter:?}"),
        format!("xp_delay {xp_delay:?}"),
        format!("guess {guess:?}"),
        format!("health_dirty {health_dirty:?}"),
        format!("xp_dirty {xp_dirty:?}"),
        format!("ack {ack:?}"),
        format!("post_effects_dirty {post_effects_dirty:?}"),
        format!("level_up_age {level_up_age:?}"),
        format!("level_up {level_up:?}"),
        format!("level_told {level_told:?}"),
        format!("effects {effects:?}"),
        format!("effects_dirty {effects_dirty:?}"),
        format!("flags_again {flags_again:?}"),
        format!("effects_again {effects_again:?}"),
        format!("attrs {attrs:?}"),
        format!("worn {worn:?}"),
        format!("attr_values {attr_values:?}"),
        format!("bonuses {bonuses:?}"),
        format!("scale_now {scale_now:?}"),
        format!("attrs_sent {attrs_sent:?}"),
        format!("attrs_changed {attrs_changed:?}"),
        format!("attrs_used {attrs_used:?}"),
        format!("age {age:?}"),
        format!("view {view:?}"),
        format!("chunk_radius {chunk_radius:?}"),
        format!("sees {sees:?}"),
        format!("env {env:?}"),
        format!("shoulder {shoulder:?}"),
        format!("shoulder_since {shoulder_since:?}"),
        format!("flying {flying:?}"),
        format!("portal {portal:?}"),
        format!("sleep {sleep:?}"),
        format!("warden {warden:?}"),
        format!("stats {stats:?}"),
        format!("stats_later {stats_later:?}"),
        format!("newcomer {newcomer:?}"),
        format!("scores_seen {scores_seen:?}"),
        format!("scores_of_dead {scores_of_dead:?}"),
        format!("turn_ended {turn_ended:?}"),
        format!("counted {counted:?}"),
        format!("carried {carried:?}"),
        format!("wear_later {wear_later:?}"),
        format!("began {began:?}"),
        format!("wear_asks {wear_asks:?}"),
        format!("wear_asked {wear_asked:?}"),
        format!("broke_later {broke_later:?}"),
        format!("emit {emit:?}"),
        format!("touch {touch:?}"),
        format!("fly_allowed {fly_allowed:?}"),
        format!("fly_speed {fly_speed:?}"),
        format!("held_still {held_still:?}"),
        format!("flat {flat:?}"),
        format!("lid {lid:?}"),
        format!("in_scene {in_scene:?}"),
        format!("area {area:?}"),
        format!("watching {watching:?}"),
        format!("hidden {hidden:?}"),
        format!("out_of_view_of {out_of_view_of:?}"),
        format!("wears {wears:?}"),
        format!("unnoticed_by {unnoticed_by:?}"),
        format!("kicked {kicked:?}"),
        format!("language {language:?}"),
        format!("played_on {played_on:?}"),
        format!("has_menu {has_menu:?}"),
        format!("cannot_see {cannot_see:?}"),
        format!("carried_over {carried_over:?}"),
        format!("told_anew {told_anew:?}"),
        format!("mirages {mirages:?}"),
        format!("seas {seas:?}"),
        format!("storm_leaves {storm_leaves:?}"),
        format!("at_mirage {at_mirage:?}"),
        format!("lights {lights:?}"),
        format!("mod_channels {mod_channels:?}"),
        format!("own_time {own_time:?}"),
        format!("own_clocks {own_clocks:?}"),
        format!("own_weather {own_weather:?}"),
        format!("own_view {own_view:?}"),
        format!("zoom {zoom:?}"),
        format!("name_tag {name_tag:?}"),
        format!("ping {ping:?}"),
        format!("extra {extra:?}"),
    ]
    .join("\n")
}

impl Sim {
    /// Before the ordinary turn: what a quiet one would leave, if nothing is to happen to them.
    pub(super) fn foresee_turn(&mut self, id: i32, by_x: &ByX) -> Option<Foreseen> {
        let (round, players) = self.quiet_round(by_x)?;
        let p = players.get_mut_aside(&id)?;
        let q = round.foresee(p)?;
        let was = (p.env.clone(), p.stats.clone(), p.melee.clone(), p.stance, p.tracker.clone(), p.portal, p.warden, p.emit);
        let counts = (p.hurt_time, p.attack_ticker, p.spawn_protection, p.xp_delay, p.impulse_grace, p.fall_fly_ticks, p.food_timer);
        p.counts_on(&q);
        let left = all_of(p);
        (p.env, p.stats, p.melee, p.stance, p.tracker, p.portal, p.warden, p.emit) = was;
        (p.hurt_time, p.attack_ticker, p.spawn_protection, p.xp_delay, p.impulse_grace, p.fall_fly_ticks, p.food_timer) = counts;
        Some(Foreseen { left, sent: sent_here(), edits: self.world.edits_begun(), mobs: self.mobs.list.touched.mark() })
    }

    /// After it: nothing happened, and it left the same.
    pub(super) fn turn_was(&self, id: i32, foreseen: &Foreseen) {
        SEEN.set(SEEN.get() + 1);
        let came = all_of(&self.players[&id]);
        let other: Vec<_> = foreseen.left.lines().zip(came.lines()).filter(|(a, b)| a != b).collect();
        assert!(other.is_empty(), "foreseen and come of a quiet turn in tick {}: {other:#?}", self.tick);
        let (sent, edits, mobs) = (sent_here() - foreseen.sent, self.world.edits_begun() - foreseen.edits, self.mobs.list.touched.since(foreseen.mobs));
        assert!(sent == 0 && edits == 0 && mobs.is_some_and(<[i32]>::is_empty), "a quiet turn in tick {}: {sent} events, {edits} blocks, mobs {mobs:?}", self.tick);
    }
}

mod tests {
    use super::super::environment_tests::join;
    use super::super::redstone_tests::{TestSim, sim, st};
    use super::SEEN;
    use super::*;

    /// The ground of these worlds (superflat: their lowest free blocks).
    const G: f64 = -60.0;

    fn floor(s: &mut TestSim) {
        let stone = st("stone", &[]);
        for (x, z) in (-24..24).flat_map(|x| (-24..24).map(move |z| (x, z))) {
            s.world.set_block(x, G as i32 - 1, z, stone);
        }
    }

    fn quiet(s: &mut TestSim) -> Vec<i32> {
        // (As if it had been worth looking in the last tick.)
        s.eng.none_quiet = 0;
        let by_x = s.players_by_x(true);
        s.quiet_turns(&by_x)
    }

    /// Who stands, flies or falls has a quiet turn; whoever something happens to has not.
    #[test]
    fn nothing_happens_to_most_players() {
        let mut s = sim("quiet");
        floor(&mut s);
        let places = [[0.5, G, 0.5], [5.5, G + 9.0, 0.5], [10.5, G + 40.0, 0.5], [15.5, G, 0.5], [0.5, G, 8.5], [5.5, G, 8.5], [5.9, G, 8.9], [10.5, G, 8.5], [15.5, G, 8.5]];
        let all: Vec<_> = places.iter().map(|&at| join(&mut s, at)).collect();
        let [stands, flies, falls, burns, eats, beside, other, swims, sneaks] = std::array::from_fn(|i| all[i].0);
        s.world.set_block(10, G as i32, 8, st("water", &[("level", "0")]));
        let p = s.players.get_mut(&flies).unwrap();
        (p.gamemode, p.flying, p.melee.grounded) = (1, true, false);
        let p = s.players.get_mut(&falls).unwrap();
        // (It walked off something, and its next step is due.)
        (p.melee.grounded, p.melee.server_vel[0], p.emit.move_dist) = (false, 0.1, 3.0);
        s.players.get_mut(&sneaks).unwrap().env.sneaking = true;
        for _ in 0..4 {
            s.run_tick();
        }
        s.players.get_mut(&burns).unwrap().env.fire = 100;
        let tick = s.tick;
        s.players.get_mut(&eats).unwrap().using = Some(crate::game::player::Using { hand: 0, item: 1, start: tick });
        let _ = (beside, other, swims);
        assert_eq!(quiet(&mut s), [stands, flies, falls, sneaks]);
        let v = s.players[&falls].melee.server_vel;
        assert!(v[1] < -0.3 && v[0] > 0.05, "{v:?}");
        // Where hardly anybody has one, nobody is looked at for a while.
        for (id, _) in &all[1..] {
            s.players.get_mut(id).unwrap().env.fire = 100;
        }
        assert_eq!(quiet(&mut s), [stands]);
        let by_x = s.players_by_x(true);
        assert!(s.quiet_turns(&by_x).is_empty() && s.eng.none_quiet > 0);
    }

    /// Players among all kinds of blocks and mobs, in all kinds of states: whatever is foreseen comes true.
    #[test]
    fn what_is_foreseen_comes_true() {
        let blocks = ["air", "air", "air", "stone", "water", "lava", "short_grass", "fire", "cobweb", "oak_fence", "magma_block", "ladder", "powder_snow", "slime_block", "soul_sand", "scaffolding", "stone_pressure_plate", "white_carpet", "oak_slab", "sweet_berry_bush"].map(|b| st(b, &[]));
        for seed in 0..6 {
            let mut r = fastrand::Rng::with_seed(seed);
            let mut s = sim("quiet-random");
            floor(&mut s);
            let all: Vec<_> = (0..8).map(|_| join(&mut s, [r.f64() * 20.0 - 10.0, G, r.f64() * 20.0 - 10.0])).collect();
            let before = SEEN.get();
            for tick in 0..600 {
                let id = all[r.usize(..all.len())].0;
                let p = s.players.get_mut(&id).unwrap();
                match r.u32(0..40) {
                    0 => p.env.sneaking = !p.env.sneaking,
                    1 => p.sprinting = !p.sprinting,
                    2 => p.env.fire = r.i32(0..60),
                    3 => p.food = r.u8(0..21),
                    4 => p.health = r.f32() * 19.0 + 1.0,
                    5 => p.gamemode = r.u8(0..4),
                    6 => p.flying = !p.flying,
                    7 => p.env.air = r.i32(1..301),
                    8 => p.env.arrows = r.i32(0..3),
                    9 => p.melee.server_vel = std::array::from_fn(|_| r.f64() - 0.5),
                    10 => p.saturation = r.f32() * 20.0,
                    11 => p.portal.cooldown = r.i32(0..30),
                    12 => (p.hurt_time, p.spawn_protection, p.xp_delay) = (r.u8(0..10), r.u32(0..60), r.u8(0..3)),
                    13 => p.exhaustion = r.f32() * 5.0,
                    14 => p.env.held = [0.25, 0.05, 0.25],
                    15 => p.emit.move_dist = r.f32() * 10.0,
                    16 => p.inv.set(r.usize(0..36), ItemStack::new(crate::data::items::item_id(["compass", "stone", "filled_map", "bow"][r.usize(..4)]).unwrap(), 1)),
                    17 => p.inv.set(inventory::HEAD, ItemStack::new(crate::data::items::item_id(["turtle_helmet", "iron_helmet", "carved_pumpkin"][r.usize(..3)]).unwrap(), 1)),
                    18 => p.inv.selected = r.usize(0..9),
                    19 => p.fall_distance = r.f64() * 3.0,
                    _ => {
                        // (Well again, or nothing would ever be quiet here.)
                        (p.health, p.food, p.exhaustion, p.env.fire, p.env.air, p.env.arrows, p.gamemode) = (20.0, 20, 0.0, -20, 300, 0, r.u8(0..2));
                        p.inv.slots.iter_mut().for_each(|s| *s = ItemStack::EMPTY);
                    }
                }
                if r.u8(..8) == 0 {
                    // (As their client says it.)
                    let p = s.players.get_mut(&id).unwrap();
                    p.snap.pos.x = (p.snap.pos.x + r.f64() * 2.0 - 1.0).clamp(-15.0, 15.0);
                    p.snap.pos.z = (p.snap.pos.z + r.f64() * 2.0 - 1.0).clamp(-15.0, 15.0);
                    p.snap.pos.y = if r.bool() { G } else { G + r.f64() * 12.0 };
                    p.melee.grounded = p.snap.pos.y == G || r.u8(..8) == 0;
                }
                if r.u8(..8) == 0 {
                    let at = [r.i32(-12..12), G as i32 + r.i32(-1..3), r.i32(-12..12)];
                    s.world.set_block(at[0], at[1], at[2], blocks[r.usize(..blocks.len())]);
                }
                if tick % 150 == 20 {
                    s.console_command(&format!("summon {} {} {G} {}", ["pig", "cow", "slime", "oak_boat"][r.usize(..4)], r.i32(-9..9), r.i32(-9..9)), false);
                }
                s.run_tick();
            }
            assert!(SEEN.get() - before > 200, "hardly any quiet turn: {}", SEEN.get() - before);
        }
    }
}
