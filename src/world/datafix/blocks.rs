//! Chunks and block states.

use super::{compound, elements, on, string, walk, Fields};
use crate::nbt::{Compound, Tag};

/// The name of a block state (`Name` until 5006): other names for blocks, new for old.
pub fn state_name(t: &mut Tag, names: &[(&str, &str)]) {
    on(t, |c| c.change("Name", |mut n| {
        super::rename(&mut n, names);
        n
    }));
}

/// The same in `stone[a=b]`.
pub fn flat_state_name(t: &mut Tag, names: &[(&str, &str)]) {
    if let Tag::String(s) = t {
        let end = s.find(['[', '{']).unwrap_or(s.len());
        let mut name = string(&s[..end]);
        super::rename(&mut name, names);
        if let Tag::String(n) = name {
            *s = n + &s[end..];
        }
    }
}

/// `LegacyBlockPropertyRenameAndFix`: another name for a property of one block.
pub fn property(c: &mut Compound, block: &str, old: &str, new: &str, f: impl FnOnce(&str) -> String) {
    if c.str("Name").is_some_and(|n| walk::short(n) == block) {
        c.inner("Properties", |p| p.rename_with(old, new, |v| Tag::String(f(v.as_str().unwrap_or("")))));
    }
}

/// `StructuresBecomeConfiguredFix`: villages, shipwrecks and the like by their kind, which
/// goes by the biomes around.
pub fn configured_structures(chunk: &mut Compound) {
    let mut biomes: Vec<String> = Vec::new();
    for s in chunk.list("sections").unwrap_or(&[]) {
        let palette = s.as_compound().and_then(|s| s.compound("biomes")).and_then(|b| b.list("palette"));
        biomes.extend(palette.unwrap_or(&[]).iter().filter_map(|b| b.as_str()).map(|b| walk::short(b).to_string()));
    }
    let new_key = |key: &str| configured(&key.to_lowercase(), &biomes).map(|k| format!("minecraft:{k}"));
    chunk.inner("structures", |s| {
        s.change("starts", |t| {
            let Tag::Compound(t) = t else { return compound([]) };
            let mut out = Compound::new();
            for (k, mut start) in t.0 {
                let there = start.as_compound().and_then(|s| s.str("id")).is_some_and(|i| i != "INVALID");
                let Some(key) = new_key(&k).filter(|k| there && out.get(k).is_none()) else { continue };
                on(&mut start, |s| s.insert("id", string(&*key)));
                out.insert(key, start);
            }
            Tag::Compound(out)
        });
        s.change("References", |t| {
            let Tag::Compound(t) = t else { return compound([]) };
            let mut out = Compound::new();
            for (k, refs) in t.0 {
                let Tag::LongArray(refs) = refs else { continue };
                let Some(key) = new_key(&k).filter(|_| !refs.is_empty()) else { continue };
                let mut all = match out.remove(&key) {
                    Some(Tag::LongArray(l)) => l,
                    _ => Vec::new(),
                };
                all.extend(refs);
                out.insert(key, Tag::LongArray(all));
            }
            Tag::Compound(out)
        });
    });
}

fn configured(key: &str, biomes: &[String]) -> Option<&'static str> {
    let by_biome: &[(&[&str], &'static str)] = match key {
        "mineshaft" => &[(&["badlands", "eroded_badlands", "wooded_badlands"], "mineshaft_mesa"), (&[], "mineshaft")],
        "shipwreck" => &[(&["beach", "snowy_beach"], "shipwreck_beached"), (&[], "shipwreck")],
        "ocean_ruin" => &[(&["warm_ocean", "lukewarm_ocean", "deep_lukewarm_ocean"], "ocean_ruin_warm"), (&[], "ocean_ruin_cold")],
        "village" => &[
            (&["desert"], "village_desert"),
            (&["savanna"], "village_savanna"),
            (&["snowy_plains"], "village_snowy"),
            (&["taiga"], "village_taiga"),
            (&[], "village_plains"),
        ],
        "ruined_portal" => &[
            (&["desert"], "ruined_portal_desert"),
            (
                &[
                    "badlands",
                    "eroded_badlands",
                    "wooded_badlands",
                    "windswept_hills",
                    "windswept_forest",
                    "windswept_gravelly_hills",
                    "savanna_plateau",
                    "windswept_savanna",
                    "stony_shore",
                    "meadow",
                    "frozen_peaks",
                    "jagged_peaks",
                    "stony_peaks",
                    "snowy_slopes",
                ],
                "ruined_portal_mountain",
            ),
            (&["bamboo_jungle", "jungle", "sparse_jungle"], "ruined_portal_jungle"),
            (
                &[
                    "deep_frozen_ocean",
                    "deep_cold_ocean",
                    "deep_ocean",
                    "deep_lukewarm_ocean",
                    "frozen_ocean",
                    "ocean",
                    "cold_ocean",
                    "lukewarm_ocean",
                    "warm_ocean",
                ],
                "ruined_portal_ocean",
            ),
            (&[], "ruined_portal"),
        ],
        "endcity" => &[(&[], "end_city")],
        "pillager_outpost" => &[(&[], "pillager_outpost")],
        "mansion" => &[(&[], "mansion")],
        "jungle_pyramid" => &[(&[], "jungle_pyramid")],
        "desert_pyramid" => &[(&[], "desert_pyramid")],
        "igloo" => &[(&[], "igloo")],
        "swamp_hut" => &[(&[], "swamp_hut")],
        "stronghold" => &[(&[], "stronghold")],
        "monument" => &[(&[], "monument")],
        "fortress" => &[(&[], "fortress")],
        "buried_treasure" => &[(&[], "buried_treasure")],
        "nether_fossil" => &[(&[], "nether_fossil")],
        "bastion_remnant" => &[(&[], "bastion_remnant")],
        _ => return None,
    };
    let (&(_, other), kinds) = by_biome.split_last()?;
    // (Of two kinds with as many biomes the one that comes first.)
    let kind = |x: &String| kinds.iter().find(|(b, _)| b.contains(&x.as_str())).map(|k| k.1);
    let mut found: Vec<(&str, usize)> = Vec::new();
    for k in biomes.iter().filter_map(kind) {
        match found.iter_mut().find(|f| f.0 == k) {
            Some(f) => f.1 += 1,
            None => found.push((k, 1)),
        }
    }
    Some(found.iter().rev().max_by_key(|f| f.1).map_or(other, |f| f.0))
}

fn no_light(chunk: &mut Compound) {
    chunk.each("sections", |s| s.drop_all(&["BlockLight", "SkyLight"]));
}

/// `ChunkDeleteIgnoredLightDataFix`.
pub fn ignored_light(chunk: &mut Compound) {
    if !chunk.flag_or("isLightOn", false) {
        no_light(chunk);
    }
}

/// `ChunkDeleteLightFix`.
pub fn light(chunk: &mut Compound) {
    chunk.remove("isLightOn");
    no_light(chunk);
}

fn overworld(chunk: &Compound) -> bool {
    chunk.compound("__context").and_then(|c| c.str("dimension")) == Some("minecraft:overworld")
}

/// `BlendingDataRemoveFromNetherEndFix`.
pub fn blending_overworld_only(chunk: &mut Compound) {
    if !overworld(chunk) {
        chunk.remove("blending_data");
    }
}

fn named(t: Option<&Tag>) -> String {
    let s = t.and_then(Tag::as_str).unwrap_or("empty");
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

/// `RemapChunkStatusFix`.
pub fn fewer_statuses(chunk: &mut Compound) {
    let new = |t: Tag| match t {
        Tag::String(_) => string(match named(Some(&t)).as_str() {
            "minecraft:liquid_carvers" => "minecraft:carvers",
            "minecraft:heightmaps" => "minecraft:spawn",
            s => s,
        }),
        t => t,
    };
    chunk.change("Status", new);
    chunk.inner("below_zero_retrogen", |r| r.change("target_status", new));
}

pub fn blending_heights(chunk: &mut Compound) {
    chunk.inner("blending_data", |b| {
        b.change("heights", |h| walk::list(elements(h).iter().map(|h| Tag::Float(h.as_f64().map_or(f32::MAX, |h| h as f32))).collect()))
    });
}

/// `MergeTerrainChunkStatusFix`.
pub fn terrain_status(chunk: &mut Compound) {
    const HALFWAY: [&str; 2] = ["minecraft:noise", "minecraft:surface"];
    let new = |s: &str| {
        string(match s {
            "minecraft:carvers" => "minecraft:terrain",
            s if HALFWAY.contains(&s) => "minecraft:biomes",
            s => s,
        })
    };
    let status = named(chunk.get("Status"));
    chunk.insert("Status", new(&status));
    let mut target = None;
    chunk.inner("below_zero_retrogen", |r| {
        let old = named(r.get("target_status"));
        r.insert("target_status", new(&old));
        target = Some(old);
    });
    let target_halfway = target.as_deref().is_some_and(|t| HALFWAY.contains(&t));
    if !HALFWAY.contains(&status.as_str()) && !target_halfway {
        return;
    }
    let only_below = target.is_some() && !target_halfway;
    chunk.drop_all(&["Heightmaps", "blending_data"]);
    chunk.each("sections", |s| {
        if !(only_below && s.number("Y", 0.0) >= 0.0) {
            s.remove("block_states");
        }
    });
}

/// `MoveNoiseBiomesFix`: the 4x4x4 biomes of the terrain are kept apart from the biomes of the
/// blocks, which are worked out from them once more.
pub fn noise_biomes(chunk: &mut Compound) {
    const ALL: [&str; 11] = [
        "empty", "structure_starts", "structure_references", "noise_biomes", "biomes", "terrain", "features", "initialize_light", "light", "spawn", "full",
    ];
    chunk.each("sections", |s| s.rename("biomes", "noise_biomes"));
    chunk.rename_with("Status", "status", |t| match t.as_str().map(walk::short) {
        Some("biomes") => string("minecraft:noise_biomes"),
        _ => t,
    });
    chunk.rename("below_zero_retrogen", "retrogen");
    let status = named(chunk.get("status"));
    let has_biomes = !ALL[..4].contains(&walk::short(&status));
    if let Some(Tag::Compound(mut r)) = chunk.remove("retrogen") {
        let target = named(r.get("target_status"));
        let mut again = Vec::new();
        let mut on = false;
        for s in ALL {
            if on || has_biomes && s == "biomes" {
                again.push(string(format!("minecraft:{s}")));
            }
            if s == walk::short(&target) {
                break;
            }
            on |= s == walk::short(&status);
        }
        if has_biomes {
            chunk.insert("status", string("minecraft:noise_biomes"));
        }
        r.insert("statuses_to_rerun", walk::list(again));
        r.insert("has_below_zero_retrogen", Tag::Byte(1));
        chunk.insert("retrogen", Tag::Compound(r));
    } else if has_biomes {
        chunk.insert("status", string("minecraft:noise_biomes"));
        chunk.insert("retrogen", compound([("statuses_to_rerun", walk::list(vec![string("minecraft:biomes")])), ("target_status", string(status))]));
    }
}

/// `BlendingDataFix`: new terrain is blended with that of older versions.
pub fn blending(chunk: &mut Compound) {
    chunk.remove("blending_data");
    if !overworld(chunk) || chunk.get("status").is_none() {
        return;
    }
    let skip = |s: &str| ["empty", "structure_starts", "structure_references", "noise_biomes", "biomes"].contains(&walk::short(s));
    let mut below_zero = false;
    if skip(&named(chunk.get("status"))) {
        let Some(r) = chunk.compound("retrogen") else { return };
        if skip(&named(r.get("target_status"))) {
            return;
        }
        below_zero = r.flag_or("has_below_zero_retrogen", false);
    }
    let (min, max) = if below_zero { (0, 16) } else { (-4, 20) };
    chunk.insert("blending_data", compound([("min_section", Tag::Int(min)), ("max_section", Tag::Int(max))]));
}

/// `ClearLevelChunkHeightmapsFix`.
pub fn heightmaps(chunk: &mut Compound) {
    chunk.inner("Heightmaps", |h| h.drop_all(&["WORLD_SURFACE", "OCEAN_FLOOR", "MOTION_BLOCKING", "MOTION_BLOCKING_NO_LEAVES"]));
}

fn is_bed(t: Option<&Tag>) -> bool {
    t.and_then(Tag::as_compound).and_then(|c| c.str("id")).is_some_and(|i| walk::short(i) == "bed")
}

/// `RemoveBlockEntityTagFix`: a bed is only a block.
pub fn no_bed(c: &mut Compound, field: &str) {
    if is_bed(c.get(field)) {
        c.remove(field);
    }
}

pub fn no_beds(chunk: &mut Compound) {
    chunk.change("block_entities", |l| {
        let mut l = elements(l);
        l.retain(|e| !is_bed(Some(e)));
        walk::list(l)
    });
}

/// `PoiTypeRemoveFix`.
pub fn no_unemployed(chunk: &mut Compound) {
    chunk.inner("Sections", |s| {
        for (_, section) in &mut s.0 {
            on(section, |s| {
                s.change("Records", |l| {
                    let mut l = elements(l);
                    l.retain(|r| {
                        let kind = r.as_compound().and_then(|r| r.str("type"));
                        kind.is_some_and(|k| !["unemployed", "nitwit"].contains(&walk::short(k)))
                    });
                    walk::list(l)
                })
            });
        }
    });
}
