//! `level.dat` and the files of `data/`.

use super::{block_pos, compound, elements, inline_pos, string, walk, Fields};
use crate::nbt::{Compound, Tag};

/// `StructureSettingsFlattenFix`.
pub fn structure_settings(settings: &mut Compound) {
    settings.inner("dimensions", |dims| {
        for (_, d) in &mut dims.0 {
            super::on(d, |d| {
                d.inner("generator", |g| {
                    g.inner("settings", |s| {
                        s.change("structures", |t| {
                            let Tag::Compound(mut t) = t else { return compound([]) };
                            let mut out = match t.remove("structures") {
                                Some(Tag::Compound(s)) => s,
                                _ => Compound::new(),
                            };
                            out.0.iter_mut().for_each(|(_, s)| super::on(s, |s| s.insert("type", string("minecraft:random_spread"))));
                            if let Some(Tag::Compound(mut s)) = t.remove("stronghold") {
                                s.insert("type", string("minecraft:concentric_rings"));
                                out.insert("minecraft:stronghold", Tag::Compound(s));
                            }
                            Tag::Compound(out)
                        })
                    })
                })
            });
        }
    });
}

pub fn overworld_preset(settings: &mut Compound) {
    settings.inner("dimensions", |dims| {
        for (_, d) in &mut dims.0 {
            walk::at("generator.biome_source.preset", d, &mut |t| super::rename(t, &[("overworld_update_1_20", "overworld")]));
        }
    });
}

/// `FeatureFlagRemoveFix`.
pub fn no_feature(level: &mut Compound, feature: &str) {
    let mut gone = level.get("removed_features").cloned().map(elements).unwrap_or_default();
    level.change("enabled_features", |l| {
        let mut l = elements(l);
        l.retain(|f| {
            let stays = f.as_str() != Some(&format!("minecraft:{feature}"));
            if !stays {
                gone.push(f.clone());
            }
            stays
        });
        walk::list(l)
    });
    if !gone.is_empty() {
        level.insert("removed_features", walk::list(gone));
    }
}

/// `LegacyDragonFightFix`.
pub fn dragon_fight(level: &mut Compound) {
    if level.get("DragonFight").is_none() {
        let old = level.compound("DimensionData").and_then(|d| d.compound("1")).and_then(|d| d.compound("DragonFight"));
        let mut fight = old.cloned().unwrap_or_default();
        fight.change("ExitPortalLocation", block_pos);
        level.insert("DragonFight", Tag::Compound(fight));
    }
}

/// `LegacyWorldBorderFix`.
pub fn world_border(level: &mut Compound) {
    let n = |k, or| level.number(k, or);
    let border = compound([
        ("center_x", Tag::Double(n("BorderCenterX", 0.0))),
        ("center_z", Tag::Double(n("BorderCenterZ", 0.0))),
        ("size", Tag::Double(n("BorderSize", 5.999997E7f32 as f64))),
        ("lerp_time", Tag::Long(level.whole("BorderSizeLerpTime").unwrap_or(0))),
        ("lerp_target", Tag::Double(n("BorderSizeLerpTarget", 0.0))),
        ("safe_zone", Tag::Double(n("BorderSafeZone", 5.0))),
        ("damage_per_block", Tag::Double(n("BorderDamagePerBlock", 0.2))),
        ("warning_blocks", Tag::Int(n("BorderWarningBlocks", 5.0) as i32)),
        ("warning_time", Tag::Int(n("BorderWarningTime", 15.0) as i32)),
    ]);
    level.drop_all(&[
        "BorderCenterX",
        "BorderCenterZ",
        "BorderSize",
        "BorderSizeLerpTime",
        "BorderSizeLerpTarget",
        "BorderSafeZone",
        "BorderDamagePerBlock",
        "BorderWarningBlocks",
        "BorderWarningTime",
    ]);
    level.insert("world_border", border);
}

/// `WorldSpawnDataFix`.
pub fn spawn(level: &mut Compound) {
    let at = ["SpawnX", "SpawnY", "SpawnZ"].map(|k| level.number(k, 0.0) as i32);
    let yaw = level.number("SpawnAngle", 0.0) as f32;
    level.drop_all(&["SpawnX", "SpawnY", "SpawnZ", "SpawnAngle"]);
    let spawn =
        [("dimension", string("minecraft:overworld")), ("pos", Tag::IntArray(at.to_vec())), ("yaw", Tag::Float(yaw)), ("pitch", Tag::Float(0.0))];
    level.insert("spawn", compound(spawn));
}

/// How the value of a rule, a text until then, is read.
#[derive(Clone, Copy)]
enum Rule {
    Yes,
    /// The rule says the opposite now.
    No,
    From(i64, i64),
}
use Rule::*;
const ANY: Rule = From(i32::MIN as i64, i32::MAX as i64);
const COUNT: Rule = From(0, i32::MAX as i64);

const RULES: [(&str, &str, Rule); 57] = [
    ("allowEnteringNetherUsingPortals", "allow_entering_nether_using_portals", Yes),
    ("announceAdvancements", "show_advancement_messages", Yes),
    ("blockExplosionDropDecay", "block_explosion_drop_decay", Yes),
    ("commandBlockOutput", "command_block_output", Yes),
    ("enableCommandBlocks", "command_blocks_work", Yes),
    ("commandBlocksEnabled", "command_blocks_work", Yes),
    ("commandModificationBlockLimit", "max_block_modifications", From(1, i32::MAX as i64)),
    ("disableElytraMovementCheck", "elytra_movement_check", No),
    ("disablePlayerMovementCheck", "player_movement_check", No),
    ("disableRaids", "raids", No),
    ("doDaylightCycle", "advance_time", Yes),
    ("doEntityDrops", "entity_drops", Yes),
    ("doImmediateRespawn", "immediate_respawn", Yes),
    ("doInsomnia", "spawn_phantoms", Yes),
    ("doLimitedCrafting", "limited_crafting", Yes),
    ("doMobLoot", "mob_drops", Yes),
    ("doMobSpawning", "spawn_mobs", Yes),
    ("doPatrolSpawning", "spawn_patrols", Yes),
    ("doTileDrops", "block_drops", Yes),
    ("doTraderSpawning", "spawn_wandering_traders", Yes),
    ("doVinesSpread", "spread_vines", Yes),
    ("doWardenSpawning", "spawn_wardens", Yes),
    ("doWeatherCycle", "advance_weather", Yes),
    ("drowningDamage", "drowning_damage", Yes),
    ("enderPearlsVanishOnDeath", "ender_pearls_vanish_on_death", Yes),
    ("fallDamage", "fall_damage", Yes),
    ("fireDamage", "fire_damage", Yes),
    ("forgiveDeadPlayers", "forgive_dead_players", Yes),
    ("freezeDamage", "freeze_damage", Yes),
    ("globalSoundEvents", "global_sound_events", Yes),
    ("keepInventory", "keep_inventory", Yes),
    ("lavaSourceConversion", "lava_source_conversion", Yes),
    ("locatorBar", "locator_bar", Yes),
    ("logAdminCommands", "log_admin_commands", Yes),
    ("maxCommandChainLength", "max_command_sequence_length", COUNT),
    ("maxCommandForkCount", "max_command_forks", COUNT),
    ("maxEntityCramming", "max_entity_cramming", COUNT),
    ("minecartMaxSpeed", "max_minecart_speed", ANY),
    ("mobExplosionDropDecay", "mob_explosion_drop_decay", Yes),
    ("mobGriefing", "mob_griefing", Yes),
    ("naturalRegeneration", "natural_health_regeneration", Yes),
    ("playersNetherPortalCreativeDelay", "players_nether_portal_creative_delay", COUNT),
    ("playersNetherPortalDefaultDelay", "players_nether_portal_default_delay", COUNT),
    ("playersSleepingPercentage", "players_sleeping_percentage", COUNT),
    ("projectilesCanBreakBlocks", "projectiles_can_break_blocks", Yes),
    ("pvp", "pvp", Yes),
    ("randomTickSpeed", "random_tick_speed", COUNT),
    ("reducedDebugInfo", "reduced_debug_info", Yes),
    ("sendCommandFeedback", "send_command_feedback", Yes),
    ("showDeathMessages", "show_death_messages", Yes),
    ("snowAccumulationHeight", "max_snow_accumulation_height", From(0, 8)),
    ("spawnMonsters", "spawn_monsters", Yes),
    ("spawnRadius", "respawn_radius", ANY),
    ("spawnerBlocksEnabled", "spawner_blocks_work", Yes),
    ("spectatorsGenerateChunks", "spectators_generate_chunks", Yes),
    ("tntExplodes", "tnt_explodes", Yes),
    ("tntExplosionDropDecay", "tnt_explosion_drop_decay", Yes),
];
const RULES_TOO: [(&str, &str, Rule); 2] = [("universalAnger", "universal_anger", Yes), ("waterSourceConversion", "water_source_conversion", Yes)];

/// What a game rule of an older version (`keepInventory`) is called today, and whether its value still
/// means the same: `raids` says the opposite of `disableRaids`.
pub fn rule_today(old: &str) -> Option<(&'static str, bool)> {
    RULES.iter().chain(&RULES_TOO).find(|(name, _, _)| *name == old).map(|(_, new, how)| (*new, !matches!(how, No)))
}

/// `GameRuleRegistryFix`.
pub fn game_rules(level: &mut Compound) {
    let yes = |t: Option<&Tag>, or: bool| t.and_then(Tag::as_str).map_or(or, |s| s.eq_ignore_ascii_case("true"));
    level.rename_with("GameRules", "game_rules", |t| {
        let Tag::Compound(mut rules) = t else { return t };
        let fire = match (yes(rules.get("doFireTick"), true), yes(rules.get("allowFireTicksAwayFromPlayer"), false)) {
            (false, _) => 0,
            (true, false) => 128,
            (true, true) => -1,
        };
        if fire != 128 {
            rules.insert("minecraft:fire_spread_radius_around_player", Tag::Int(fire));
        }
        rules.drop_all(&["spawnChunkRadius", "entitiesWithPassengersCanUsePortals", "gameLoopFunction", "doFireTick", "allowFireTicksAwayFromPlayer"]);
        for (old, new, how) in RULES.iter().chain(&RULES_TOO) {
            rules.rename_with(old, &format!("minecraft:{new}"), |t| match how {
                Yes => Tag::Byte(yes(Some(&t), false) as i8),
                No => Tag::Byte(!yes(Some(&t), false) as i8),
                From(min, max) => match t.as_str().and_then(|s| s.parse::<i32>().ok()) {
                    Some(n) => Tag::Int((n as i64).clamp(*min, *max) as i32),
                    None => t,
                },
            });
        }
        Tag::Compound(rules)
    });
}

/// `DayTimeToClockFix`.
pub fn clocks(level: &mut Compound) {
    let time = level.whole("Time").unwrap_or(0);
    let day = level.whole("DayTime").unwrap_or(time);
    level.remove("DayTime");
    let clock = compound([("total_ticks", Tag::Long(day)), ("paused", Tag::Byte(0))]);
    level.insert("world_clocks", compound([("minecraft:overworld", clock)]));
}

/// `LevelDatDifficultyFix`.
pub fn difficulty(level: &mut Compound) {
    let name = match level.number("Difficulty", 2.0) as i32 {
        0 => "peaceful",
        1 => "easy",
        3 => "hard",
        _ => "normal",
    };
    let settings = compound([
        ("difficulty", string(name)),
        ("hardcore", Tag::Byte(level.flag_or("hardcore", false) as i8)),
        ("locked", Tag::Byte(level.flag_or("DifficultyLocked", false) as i8)),
    ]);
    level.drop_all(&["Difficulty", "hardcore", "DifficultyLocked"]);
    level.insert("difficulty_settings", settings);
}

/// `LevelDatToSavedDataPreparationFix`: what moves to files of its own.
pub fn prepare_files(level: &mut Compound) {
    level.rename("DragonFight", "dragon_fight");
    level.inner("dragon_fight", |f| {
        for (old, new) in [
            ("NeedsStateScanning", "needs_state_scanning"),
            ("DragonKilled", "dragon_killed"),
            ("PreviouslyKilled", "previously_killed"),
            ("Dragon", "dragon_uuid"),
            ("ExitPortalLocation", "exit_portal_location"),
            ("Gateways", "gateways"),
        ] {
            f.rename(old, new);
        }
        if f.flag_or("IsRespawning", false) {
            f.insert("respawn_stage", string("start"));
            f.insert("respawn_time", Tag::Int(0));
        }
        f.remove("IsRespawning");
    });
    let whole = |level: &Compound, k, or: i32| Tag::Int(level.number(k, or as f64) as i32);
    let trader = [("spawn_delay", whole(level, "WanderingTraderSpawnDelay", 24000)), ("spawn_chance", whole(level, "WanderingTraderSpawnChance", 25))];
    level.insert("wandering_trader_migration_data", compound(trader));
    level.drop_all(&["WanderingTraderSpawnDelay", "WanderingTraderSpawnChance", "WanderingTraderId"]);
    let weather = [
        ("clear_weather_time", whole(level, "clearWeatherTime", 0)),
        ("rain_time", whole(level, "rainTime", 0)),
        ("thunder_time", whole(level, "thunderTime", 0)),
        ("raining", Tag::Byte(level.flag_or("raining", false) as i8)),
        ("thundering", Tag::Byte(level.flag_or("thundering", false) as i8)),
    ];
    level.drop_all(&["clearWeatherTime", "rainTime", "thunderTime", "raining", "thundering"]);
    level.insert("weather_data", compound(weather));
    level.each("ScheduledEvents", |e| {
        e.rename("Name", "id");
        e.rename("TriggerTime", "trigger_time");
        e.rename("Callback", "callback");
        e.inner("callback", |c| {
            c.rename("Type", "type");
            c.rename("Name", "id");
        });
    });
    let events = level.remove("ScheduledEvents").unwrap_or_else(|| walk::list(vec![]));
    level.insert("scheduled_events", compound([("events", events)]));
    level.rename("WorldGenSettings", "world_gen_settings");
    level.inner("world_gen_settings", |s| s.rename("generate_features", "generate_structures"));
}

// ---------------- files of `data/` ----------------

pub fn sequences(file: &mut Compound) {
    file.change("data", |d| compound([("sequences", d)]));
}

pub fn display_slots(file: &mut Compound) {
    const TEAMS: [&str; 16] = [
        "black", "dark_blue", "dark_green", "dark_aqua", "dark_red", "dark_purple", "gold", "gray", "dark_gray", "blue", "green", "aqua", "red",
        "light_purple", "yellow", "white",
    ];
    file.inner("data", |d| {
        d.inner("DisplaySlots", |s| {
            for (k, _) in &mut s.0 {
                let Some(n) = k.strip_prefix("slot_").and_then(|n| n.parse::<usize>().ok()) else { continue };
                *k = match n {
                    0 => "list".into(),
                    1 => "sidebar".into(),
                    2 => "below_name".into(),
                    3..19 => format!("sidebar.team.{}", TEAMS[n - 3]),
                    _ => continue,
                };
            }
        })
    });
}

pub fn map_banner_pos(file: &mut Compound) {
    file.inner("data", |d| d.each("banners", |b| b.change("Pos", block_pos)));
}

pub fn map_marks(file: &mut Compound) {
    file.inner("data", |d| {
        d.each("frames", |f| {
            f.rename_with("Pos", "pos", block_pos);
            f.rename("Rotation", "rotation");
            f.rename("EntityId", "entity_id");
        });
        d.each("banners", |b| {
            b.rename("Pos", "pos");
            b.rename("Color", "color");
            b.rename("Name", "name");
        });
    });
}

/// `ForcedChunkToTicketFix`.
pub fn forced_chunks(file: &mut Compound) {
    file.inner("data", |d| {
        d.rename_with("Forced", "tickets", |l| {
            let ticket = |at| {
                compound([("type", string("minecraft:forced")), ("level", Tag::Int(31)), ("ticks_left", Tag::Long(0)), ("chunk_pos", at)])
            };
            walk::list(elements(l).into_iter().map(ticket).collect())
        })
    });
}

pub fn ticket_pos(file: &mut Compound) {
    file.inner("data", |d| {
        d.each("tickets", |t| {
            t.change("chunk_pos", |p| {
                let p = match p {
                    Tag::Long(p) => p,
                    _ => 0,
                };
                Tag::IntArray(vec![p as i32, (p >> 32) as i32])
            })
        })
    });
}

pub fn raids(file: &mut Compound) {
    file.inner("data", |d| {
        d.rename("Raids", "raids");
        d.each("raids", |r| {
            inline_pos(r, ["CX", "CY", "CZ"], "center");
            for (old, new) in [
                ("Id", "id"),
                ("Started", "started"),
                ("Active", "active"),
                ("TicksActive", "ticks_active"),
                ("BadOmenLevel", "raid_omen_level"),
                ("GroupsSpawned", "groups_spawned"),
                ("PreRaidTicks", "cooldown_ticks"),
                ("PostRaidTicks", "post_raid_ticks"),
                ("TotalHealth", "total_health"),
                ("NumGroups", "group_count"),
                ("Status", "status"),
                ("HeroesOfTheVillage", "heroes_of_the_village"),
            ] {
                r.rename(old, new);
            }
        });
        d.rename("Tick", "tick");
        d.rename("NextAvailableID", "next_id");
    });
}

pub fn border_warning(file: &mut Compound) {
    file.inner("data", |d| d.change("warning_time", |t| Tag::Int((t.as_f64().unwrap_or(15.0) as i32).wrapping_mul(20))));
}
