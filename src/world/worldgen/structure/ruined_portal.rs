//! Ruined portals (`RuinedPortalStructure`, `RuinedPortalPiece`).

use super::bb::BoundingBox;
use super::piece::{Mirror, PieceBase, Rotation};
use super::template::{Processor, Settings, TemplatePiece};
use super::{Gc, Piece};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::aquifer::{AIR, SOLID};
use crate::world::worldgen::feature::level::*;
use crate::world::worldgen::rand::Random;
use crate::world::worldgen::terrain::Generator;
use serde_json::{Value, json};
use std::sync::Arc;

const PORTALS: [&str; 10] = ["portal_1", "portal_2", "portal_3", "portal_4", "portal_5", "portal_6", "portal_7", "portal_8", "portal_9", "portal_10"];
const GIANT: [&str; 3] = ["giant_portal_1", "giant_portal_2", "giant_portal_3"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Placement {
    OnLandSurface,
    PartlyBuried,
    OnOceanFloor,
    InMountain,
    Underground,
    InNether,
}

impl Placement {
    const NAMES: [&'static str; 6] = ["on_land_surface", "partly_buried", "on_ocean_floor", "in_mountain", "underground", "in_nether"];
    const ALL: [Placement; 6] =
        [Placement::OnLandSurface, Placement::PartlyBuried, Placement::OnOceanFloor, Placement::InMountain, Placement::Underground, Placement::InNether];
    fn parse(s: &str) -> Placement {
        Self::NAMES.iter().position(|n| *n == s).map_or(Placement::OnLandSurface, |i| Self::ALL[i])
    }
    fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
    /// `getHeightMapType`.
    fn heightmap(self) -> Hm {
        if self == Placement::OnOceanFloor { Hm::OceanFloorWg } else { Hm::WorldSurfaceWg }
    }
}

/// `RuinedPortalPiece.Properties`.
#[derive(Clone, Copy)]
struct Props {
    cold: bool,
    mossiness: f32,
    air_pocket: bool,
    overgrown: bool,
    vines: bool,
    blackstone: bool,
}

struct Setup {
    placement: Placement,
    air_pocket: f32,
    mossiness: f32,
    overgrown: bool,
    vines: bool,
    can_be_cold: bool,
    blackstone: bool,
    weight: f32,
}

fn setups(j: &Value) -> Vec<Setup> {
    let f = |v: &Value, k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
    let b = |v: &Value, k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
    j.get("setups")
        .and_then(|s| s.as_array())
        .map(|a| {
            a.iter()
                .map(|s| Setup {
                    placement: Placement::parse(s.get("placement").and_then(|p| p.as_str()).unwrap_or("")),
                    air_pocket: f(s, "air_pocket_probability"),
                    mossiness: f(s, "mossiness"),
                    overgrown: b(s, "overgrown"),
                    vines: b(s, "vines"),
                    can_be_cold: b(s, "can_be_cold"),
                    blackstone: b(s, "replace_with_blackstone"),
                    weight: f(s, "weight"),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn rule(input: Value, output: &str) -> Value {
    json!({"input_predicate": input, "location_predicate": {"predicate_type": "minecraft:always_true"}, "output_state": output})
}
fn random_match(block: &str, p: f32) -> Value {
    json!({"predicate_type": "minecraft:random_block_match", "block": block, "probability": p})
}
fn exact(block: &str) -> Value {
    json!({"predicate_type": "minecraft:block_match", "block": block})
}

/// `makeSettings`.
fn settings(m: Mirror, r: Rotation, placement: Placement, pivot: P, p: &Props) -> Settings {
    let ignore = if p.air_pocket { Processor::ignore(&["structure_block"]) } else { Processor::ignore(&["structure_block", "air"]) };
    let mut rules = vec![rule(random_match("minecraft:gold_block", 0.3), "minecraft:air")];
    rules.push(if placement == Placement::OnOceanFloor {
        rule(exact("minecraft:lava"), "minecraft:magma_block")
    } else if p.cold {
        rule(exact("minecraft:lava"), "minecraft:netherrack")
    } else {
        rule(random_match("minecraft:lava", 0.2), "minecraft:magma_block")
    });
    if !p.cold {
        rules.push(rule(random_match("minecraft:netherrack", 0.07), "minecraft:magma_block"));
    }
    let parse = |v: Value| Arc::new(Processor::parse(&v).expect("ruined portal processor"));
    let mut processors = vec![
        Arc::new(ignore),
        parse(json!({"processor_type": "minecraft:rule", "rules": rules})),
        parse(json!({"processor_type": "minecraft:block_age", "mossiness": p.mossiness})),
        parse(json!({"processor_type": "minecraft:protected_blocks", "value": "#minecraft:features_cannot_replace"})),
        parse(json!({"processor_type": "minecraft:lava_submerged_block"})),
    ];
    if p.blackstone {
        processors.push(parse(json!({"processor_type": "minecraft:blackstone_replace"})));
    }
    Settings { rotation: r, mirror: m, pivot, processors, ..Default::default() }
}

pub struct RuinedPortal {
    t: TemplatePiece,
    placement: Placement,
    props: Props,
}

/// `Mth.randomBetweenInclusive`.
fn between(r: &mut Random, min: i32, max: i32) -> i32 {
    r.next_int_bound(max - min + 1) + min
}

/// `findSuitableY`.
#[allow(clippy::too_many_arguments)]
fn suitable_y(gc: &mut Gc, placement: Placement, air_pocket: bool, surface_y: i32, y_span: i32, bb: &BoundingBox) -> i32 {
    let min_y = gc.min_y + 15;
    let r = &mut gc.random;
    let within = |r: &mut Random, lo: i32, hi: i32| if lo < hi { between(r, lo, hi) } else { hi };
    let new_y = match placement {
        Placement::InNether => {
            if air_pocket {
                between(r, 32, 100)
            } else if r.next_float() < 0.5 {
                between(r, 27, 29)
            } else {
                between(r, 29, 100)
            }
        }
        Placement::InMountain => within(r, 70, surface_y - y_span),
        Placement::Underground => within(r, min_y, surface_y - y_span),
        Placement::PartlyBuried => surface_y - y_span + between(r, 2, 8),
        _ => surface_y,
    };
    let columns: Vec<(i32, Vec<u16>)> =
        [(bb.min_x, bb.min_z), (bb.max_x, bb.min_z), (bb.min_x, bb.max_z), (bb.max_x, bb.max_z)].iter().map(|&(x, z)| gc.g.base_column(x, z)).collect();
    // NoiseColumn.getBlock: AIR outside the stored range
    let at = |c: &(i32, Vec<u16>), y: i32| {
        let i = y - c.0;
        if i >= 0 && (i as usize) < c.1.len() { c.1[i as usize] } else { AIR }
    };
    let ocean = placement == Placement::OnOceanFloor;
    let mut y = new_y;
    while y > min_y {
        let mut on_ground = 0;
        for c in &columns {
            let b = at(c, y);
            if if ocean { b == SOLID } else { b != AIR } {
                on_ground += 1;
                if on_ground == 3 {
                    return y;
                }
            }
        }
        y -= 1;
    }
    y
}

/// `RuinedPortalStructure.findGenerationPoint`.
pub fn generate(gc: &mut Gc) -> Option<Vec<Box<dyn Piece>>> {
    let all = setups(&gc.def.json);
    let setup = if all.len() > 1 {
        let total: f32 = all.iter().map(|s| s.weight).sum();
        let mut pick = gc.random.next_float();
        let mut chosen = None;
        for s in &all {
            pick -= s.weight / total;
            if pick < 0.0 {
                chosen = Some(s);
                break;
            }
        }
        chosen?
    } else {
        all.first()?
    };
    // sample(): 0 and 1 draw nothing
    let air_pocket = if setup.air_pocket == 0.0 {
        false
    } else if setup.air_pocket == 1.0 {
        true
    } else {
        gc.random.next_float() < setup.air_pocket
    };
    let name = if gc.random.next_float() < 0.05 {
        GIANT[gc.random.next_int_bound(GIANT.len() as i32) as usize]
    } else {
        PORTALS[gc.random.next_int_bound(PORTALS.len() as i32) as usize]
    };
    let loc = format!("minecraft:ruined_portal/{name}");
    let template = super::template::get(&loc);
    let rotation = Rotation::random(&mut gc.random);
    let mirror = if gc.random.next_float() < 0.5 { Mirror::None } else { Mirror::FrontBack };
    let pivot = P::new(template.size.x / 2, 0, template.size.z / 2);
    let base = P::new(gc.cx * 16, 0, gc.cz * 16);
    let bb = template.bounding_box(base, rotation, pivot, mirror);
    let center = bb.center();
    let surface_y = gc.first_free_height(center.x, center.z, setup.placement.heightmap()) - 1;
    let y = suitable_y(gc, setup.placement, air_pocket, surface_y, bb.y_span(), &bb);
    let origin = P::new(base.x, y, base.z);
    if !gc.is_valid_biome(origin) {
        return None;
    }
    let cold = setup.can_be_cold && {
        let b = gc.g.biome_at(&mut gc.climate, origin.x >> 2, origin.y >> 2, origin.z >> 2);
        crate::world::worldgen::biome::cold_enough_to_snow(b, origin.x, origin.y, origin.z, gc.g.settings.sea_level)
    };
    let props = Props { cold, mossiness: setup.mossiness, air_pocket, overgrown: setup.overgrown, vines: setup.vines, blackstone: setup.blackstone };
    let s = settings(mirror, rotation, setup.placement, pivot, &props);
    let piece = RuinedPortal { t: TemplatePiece::new("rupo", 0, &loc, loc.clone(), s, origin), placement: setup.placement, props };
    Some(vec![Box::new(piece)])
}

const NETHERRACK_BY_DISTANCE: [f32; 14] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.9, 0.9, 0.8, 0.7, 0.6, 0.4, 0.2];

impl RuinedPortal {
    fn replaceable(&self, s: u16) -> bool {
        let b = block_of(s);
        b != blocks().air
            && block_name(s) != "obsidian"
            && !in_tag(s, tag("features_cannot_replace"))
            && (self.placement == Placement::InNether || b != blocks().lava)
    }

    fn netherrack_or_magma(&self, r: &mut Random, w: &mut Region, p: P) {
        if self.replaceable(w.get(p)) {
            let s = if !self.props.cold && r.next_float() < 0.07 { default_state("magma_block") } else { default_state("netherrack") };
            w.set3(p, s);
        }
    }

    fn drip_column(&self, r: &mut Random, w: &mut Region, p: P) {
        let mut cur = p;
        self.netherrack_or_magma(r, w, cur);
        let mut cap = 8;
        while cap > 0 && r.next_float() < 0.5 {
            cur = cur.below();
            cap -= 1;
            self.netherrack_or_magma(r, w, cur);
        }
    }

    fn leaves_above(&self, r: &mut Random, w: &mut Region, p: P) {
        if r.next_float() < 0.5 && block_name(w.get(p)) == "netherrack" && is_air(w.get(p.above())) {
            w.set3(p.above(), with_prop(default_state("jungle_leaves"), "persistent", "true"));
        }
    }

    fn vines(&self, r: &mut Random, w: &mut Region, p: P) {
        let s = w.get(p);
        if !is_air(s) && block_name(s) != "vine" {
            let d = Dir::random_horizontal(r);
            let n = p.rel(d);
            if is_air(w.get(n)) && facts().collision_face_full(s, d) {
                w.set3(n, with_prop(default_state("vine"), d.opposite().name(), "true"));
            }
        }
    }

    fn spread_netherrack(&self, r: &mut Random, w: &mut Region) {
        let bb = self.t.b.bb;
        let follow = matches!(self.placement, Placement::OnLandSurface | Placement::OnOceanFloor);
        let c = bb.center();
        let max = NETHERRACK_BY_DISTANCE.len() as i32;
        let avg_width = (bb.x_span() + bb.z_span()) / 2;
        let adjust = r.next_int_bound(1.max(8 - avg_width / 2));
        for x in c.x - max..=c.x + max {
            for z in c.z - max..=c.z + max {
                let distance = (x - c.x).abs() + (z - c.z).abs();
                let adjusted = 0.max(distance + adjust);
                if adjusted < max && r.next_double() < NETHERRACK_BY_DISTANCE[adjusted as usize] as f64 {
                    let surface = w.height_at(self.placement.heightmap(), x, z) - 1;
                    let y = if follow { surface } else { bb.min_y.min(surface) };
                    let p = P::new(x, y, z);
                    if (y - bb.min_y).abs() <= 3 && self.replaceable(w.get(p)) {
                        self.netherrack_or_magma(r, w, p);
                        if self.props.overgrown {
                            self.leaves_above(r, w, p);
                        }
                        self.drip_column(r, w, p.below());
                    }
                }
            }
        }
    }
}

impl Piece for RuinedPortal {
    fn base(&self) -> &PieceBase {
        &self.t.b
    }
    fn base_mut(&mut self) -> &mut PieceBase {
        &mut self.t.b
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    // (Netherrack, up to 14 blocks from its middle.)
    fn spills(&self) -> bool {
        true
    }

    fn save(&self, t: &mut Compound) {
        self.t.save(t);
        t.insert("Rotation", Tag::String(self.t.settings.rotation.name().into()));
        t.insert("Mirror", Tag::String(self.t.settings.mirror.name().into()));
        t.insert("VerticalPlacement", Tag::String(self.placement.name().into()));
        let p = &self.props;
        let mut c = Compound::new();
        c.insert("cold", Tag::Byte(p.cold as i8));
        c.insert("mossiness", Tag::Float(p.mossiness));
        c.insert("air_pocket", Tag::Byte(p.air_pocket as i8));
        c.insert("overgrown", Tag::Byte(p.overgrown as i8));
        c.insert("vines", Tag::Byte(p.vines as i8));
        c.insert("replace_with_blackstone", Tag::Byte(p.blackstone as i8));
        t.insert("Properties", Tag::Compound(c));
    }

    fn place(&mut self, w: &mut Region, _g: &Generator, r: &mut Random, cbb: &BoundingBox, ref_pos: P) {
        // the chunk holding the portal's middle places all of it
        let bb = self.t.template.bounding_box_for(&self.t.settings, self.t.pos);
        if !cbb.is_inside(bb.center()) {
            return;
        }
        let mut wide = *cbb;
        wide.encapsulate(&bb);
        self.t.place(w, r, &wide, ref_pos, |_, _, _, _, _| {});
        self.spread_netherrack(r, w);
        // addNetherrackDripColumnsBelowPortal
        let b = self.t.b.bb;
        for x in b.min_x + 1..b.max_x {
            for z in b.min_z + 1..b.max_z {
                let p = P::new(x, b.min_y, z);
                if block_name(w.get(p)) == "netherrack" {
                    self.drip_column(r, w, p.below());
                }
            }
        }
        if self.props.vines || self.props.overgrown {
            let b = self.t.b.bb;
            for z in b.min_z..=b.max_z {
                for y in b.min_y..=b.max_y {
                    for x in b.min_x..=b.max_x {
                        let p = P::new(x, y, z);
                        if self.props.vines {
                            self.vines(r, w, p);
                        }
                        if self.props.overgrown {
                            self.leaves_above(r, w, p);
                        }
                    }
                }
            }
        }
    }
}

/// The piece as it was saved.
pub fn read(_id: &str, c: &Compound) -> Option<Box<dyn Piece>> {
    let (name, pos) = TemplatePiece::read(c)?;
    let size = super::template::get(name).size;
    let p = c.compound("Properties")?;
    let props = Props {
        cold: p.flag("cold"),
        mossiness: p.float("mossiness").unwrap_or(0.0) as f32,
        air_pocket: p.flag("air_pocket"),
        overgrown: p.flag("overgrown"),
        vines: p.flag("vines"),
        blackstone: p.flag("replace_with_blackstone"),
    };
    let placement = Placement::parse(c.str("VerticalPlacement")?);
    let (mirror, rotation) = (Mirror::from_name(c.str("Mirror")?)?, Rotation::from_name(c.str("Rotation")?)?);
    let s = settings(mirror, rotation, placement, P::new(size.x / 2, 0, size.z / 2), &props);
    Some(Box::new(RuinedPortal { t: TemplatePiece::new("rupo", 0, name, name.to_string(), s, pos), placement, props }))
}
