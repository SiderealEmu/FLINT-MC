//! GPU experiment (tests only): what the experiment's own small program (`experiments/gpu`)
//! works on. `gpu_export` writes the compiled density functions of a seed, with their noises,
//! and what the CPU makes of them for a square of chunks, to hold the GPU's answers against.

use super::biome::{self, Source};
use super::router;
use super::sampler::Sampler;
use super::noise::NoiseStack;
use super::sampler::Ctx;
use super::spline::Spline;
use super::terrain::Generator;
use super::volume::Volume;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

fn f(v: f32) -> Value {
    json!(v.to_bits())
}

fn d(v: f64) -> Value {
    json!(format!("{:016x}", v.to_bits()))
}

/// Samplers as nested lists: the name, then what it has, in the order `Sampler` has it.
#[derive(Default)]
struct Export {
    seen: HashSet<usize>,
    noises: Vec<(*const NoiseStack, Value)>,
}

impl Export {
    fn noise(&mut self, n: &Arc<NoiseStack>) -> Value {
        let at = Arc::as_ptr(n);
        let i = self.noises.iter().position(|k| k.0 == at).unwrap_or_else(|| {
            let layers: Vec<Value> = n.layers.iter().map(|(p, freq, amp)| p.export(d(*freq), f(*amp))).collect();
            self.noises.push((at, json!(layers)));
            self.noises.len() - 1
        });
        json!(i)
    }

    fn spline(s: &Spline<usize>) -> Value {
        match s {
            Spline::Const(v) => f(*v),
            Spline::Multi(m) => json!([
                m.coord,
                m.locs.iter().map(|v| f(*v)).collect::<Vec<_>>(),
                m.values.iter().map(Self::spline).collect::<Vec<_>>(),
                m.ders.iter().map(|v| f(*v)).collect::<Vec<_>>()
            ]),
        }
    }

    fn go(&mut self, s: &Sampler) -> Value {
        use Sampler::*;
        match s {
            Const(v) => json!(["Const", f(*v)]),
            BlendAlpha => json!(["Const", f(1.0)]),
            BlendOffset | Beardifier => json!(["Const", f(0.0)]),
            Noise { n, xz, y } => json!(["Noise", self.noise(n), d(*xz), d(*y)]),
            NoiseXz { sx, sz, n, xz, y } => json!(["NoiseXz", self.go(sx), self.go(sz), self.noise(n), d(*xz), d(*y)]),
            ShiftB(n) => json!(["ShiftB", self.noise(n)]),
            Abs(i) => json!(["Abs", self.go(i)]),
            Square(i) => json!(["Square", self.go(i)]),
            Cube(i) => json!(["Cube", self.go(i)]),
            Negate(i) => json!(["Negate", self.go(i)]),
            Reciprocal(i) => json!(["Reciprocal", self.go(i)]),
            Squeeze(i) => json!(["Squeeze", self.go(i)]),
            LeakyRelu(i, c) => json!(["LeakyRelu", self.go(i), f(*c)]),
            ConstAdd(i, c) => json!(["ConstAdd", self.go(i), f(*c)]),
            ConstSub(c, i) => json!(["ConstSub", self.go(i), f(*c)]),
            ConstMul(i, c) => json!(["ConstMul", self.go(i), f(*c)]),
            ConstDiv(c, i) => json!(["ConstDiv", self.go(i), f(*c)]),
            ConstMin(i, c) => json!(["ConstMin", self.go(i), f(*c)]),
            ConstMax(i, c) => json!(["ConstMax", self.go(i), f(*c)]),
            Clamp(i, a, b) => json!(["Clamp", self.go(i), f(*a), f(*b)]),
            Add(l, r) => json!(["Add", self.go(l), self.go(r)]),
            Sub(l, r) => json!(["Sub", self.go(l), self.go(r)]),
            Mul(l, r) => json!(["Mul", self.go(l), self.go(r)]),
            Div(l, r) => json!(["Div", self.go(l), self.go(r)]),
            Min(l, r, _) => json!(["Min", self.go(l), self.go(r)]),
            Max(l, r, _) => json!(["Max", self.go(l), self.go(r)]),
            Lerp(a, x, y) => json!(["Lerp", self.go(a), self.go(x), self.go(y)]),
            LerpConstFirst(a, c, y) => json!(["Lerp", self.go(a), ["Const", f(*c)], self.go(y)]),
            LerpConstSecond(a, x, c) => json!(["Lerp", self.go(a), self.go(x), ["Const", f(*c)]]),
            RangeChoiceConst { input, min, max, inside, outside } => {
                json!(["RangeChoice", self.go(input), f(*min), f(*max), ["Const", f(*inside)], ["Const", f(*outside)]])
            }
            RangeChoice { input, min, max, inside, outside } => json!(["RangeChoice", self.go(input), f(*min), f(*max), self.go(inside), self.go(outside)]),
            Select1 { input, threshold, below, above } => json!(["Select", self.go(input), [f(*threshold)], [self.go(below), self.go(above)]]),
            Select { input, thresholds, samplers } => {
                let input = self.go(input);
                let all: Vec<Value> = samplers.iter().map(|s| self.go(s)).collect();
                json!(["Select", input, thresholds.iter().map(|v| f(*v)).collect::<Vec<_>>(), all])
            }
            // (The first time with what it holds.)
            Cache(id, i) => {
                if self.seen.insert(*id) {
                    json!(["Cache", id, self.go(i)])
                } else {
                    json!(["Cache", id])
                }
            }
            Blend(i) => self.go(i),
            UpscaleNearest { input, cell } => json!(["UpscaleNearest", self.go(input), cell]),
            Upscale { input, mode, cell, .. } => json!(["Upscale", self.go(input), cell, mode.map(|m| format!("{m:?}"))]),
            SliceX(i, c) => json!(["SliceX", self.go(i), c]),
            SliceY(i, c) => json!(["SliceY", self.go(i), c]),
            SliceZ(i, c) => json!(["SliceZ", self.go(i), c]),
            SliceXz(i, a, c) => json!(["SliceXz", self.go(i), a, c]),
            FindTopSurface { density, upper, lower, cell } => json!(["FindTopSurface", self.go(density), self.go(upper), lower, cell]),
            Spline(s) => {
                let coords: Vec<Value> = s.coords.iter().map(|c| self.go(c)).collect();
                json!(["Spline", Self::spline(&s.spline), coords])
            }
            Gradient { axis, g, from_value, factor } => {
                use super::sampler::Gradient as G;
                let G::Clamped { from, min, max } = g else { panic!("a gradient the experiment does not know") };
                json!(["Gradient", format!("{axis:?}"), from, min, max, f(*from_value), f(*factor)])
            }
            _ => panic!("a function the experiment does not know"),
        }
    }
}

/// FLINT_GPU_OUT: folder. FLINT_GPU_N: side of the square in chunks (16), _AT: its corner.
/// functions.json; est.bin, density.bin, climate.bin: floats, chunk after chunk (by z, then x).
#[test]
#[ignore]
fn gpu_export() {
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let n: i32 = var("FLINT_GPU_N", "16").parse().unwrap();
    let at: Vec<i32> = var("FLINT_GPU_AT", "-2,-10").split(',').map(|v| v.parse().unwrap()).collect();
    let seed: i64 = var("FLINT_BENCH_SEED", "12345").parse().unwrap();
    let out = std::path::PathBuf::from(var("FLINT_GPU_OUT", "/tmp/gpu/data"));
    std::fs::create_dir_all(&out).unwrap();
    let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), seed, -64, 384).unwrap();
    let mut e = Export::default();
    // The caches are numbered over all functions, so each file part repeats what it needs.
    let mut part = |list: &[usize]| {
        e.seen.clear();
        json!(list.iter().map(|i| e.go(&g.rs.router[*i])).collect::<Vec<_>>())
    };
    let climate = [router::TEMPERATURE, router::VEGETATION, router::CONTINENTS, router::EROSION, router::DEPTH, router::RIDGES];
    let (shape, est, cl) = (part(&[router::FINAL_DENSITY]), part(&[router::SURFACE_LEVEL]), part(&climate));
    let noises: Vec<Value> = e.noises.iter().map(|n| n.1.clone()).collect();
    let bytes = |v: &[f32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let (mut ests, mut dens, mut cls) = (Vec::new(), Vec::new(), Vec::new());
    let mut spent = [0f64; 3];
    super::sampler::keep_buffers(true);
    for cz in at[1]..at[1] + n {
        for cx in at[0]..at[0] + n {
            let mut ctx = Ctx::cached();
            let t = Instant::now();
            let grid = Volume::stepped(5, 1, 5, cx << 4, 0, cz << 4, 4, 1, 4);
            let mut v = vec![0f32; grid.size()];
            g.rs.router[router::SURFACE_LEVEL].sample_volume(&mut ctx, &mut v, &grid);
            spent[0] += t.elapsed().as_secs_f64();
            ests.extend(bytes(&v));
            let t = Instant::now();
            let vol = Volume::blocks(16, 384, 16, cx << 4, -64, cz << 4);
            let mut v = vec![0f32; vol.size()];
            g.rs.router[router::FINAL_DENSITY].sample_volume(&mut ctx, &mut v, &vol);
            spent[1] += t.elapsed().as_secs_f64();
            dens.extend(bytes(&v));
            let t = Instant::now();
            let vol = Volume::stepped(4, 96, 4, cx << 4, -64, cz << 4, 4, 4, 4);
            let mut ctx = Ctx::cached();
            for i in climate {
                let mut v = vec![0f32; vol.size()];
                g.rs.router[i].sample_volume(&mut ctx, &mut v, &vol);
                cls.extend(bytes(&v));
            }
            spent[2] += t.elapsed().as_secs_f64();
        }
    }
    let ms = spent.map(|s| s * 1e3 / (n * n) as f64);
    eprintln!("ms a chunk on one thread: surface level {:.3}, density (whole height) {:.3}, climate {:.3}", ms[0], ms[1], ms[2]);
    let all = json!({ "n": n, "at": at, "min_y": -64, "height": 384, "noises": noises, "density": shape[0], "surface": est[0], "climate": cl, "cpu_ms": ms });
    std::fs::write(out.join("functions.json"), all.to_string()).unwrap();
    std::fs::write(out.join("est.bin"), ests).unwrap();
    std::fs::write(out.join("density.bin"), dens).unwrap();
    std::fs::write(out.join("climate.bin"), cls).unwrap();
}

/// Where the time of a surface chunk goes, on one thread: ms a chunk of each part.
#[test]
#[ignore]
fn gpu_far_parts() {
    super::sampler::keep_buffers(true);
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let n: i32 = var("FLINT_GPU_N", "24").parse().unwrap();
    let at: Vec<i32> = var("FLINT_GPU_AT", "-2,-10").split(',').map(|v| v.parse().unwrap()).collect();
    let make = || Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
    let chunks: Vec<(i32, i32)> = (0..n * n).map(|i| (at[0] + i % n, at[1] + i / n)).collect();
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3 / chunks.len() as f64;
    // Whole, as the server makes them (each biome cell once, for whoever asks first).
    let g = make();
    let t = Instant::now();
    let mut protos: Vec<_> = chunks.iter().map(|&(x, z)| g.generate_far(x, z)).collect();
    let whole = ms(t);
    let t = Instant::now();
    let mut made = 0;
    for z in 1..n - 1 {
        for x in 1..n - 1 {
            let mut nine: Vec<Option<&mut super::terrain::Proto>> = protos.iter_mut().map(Some).collect();
            let list = (0..9).map(|i| nine[((z - 1 + i / 3) * n + x - 1 + i % 3) as usize].take().unwrap()).collect();
            g.decorate_far(list, None);
            made += 1;
        }
    }
    let features = t.elapsed().as_secs_f64() * 1e3 / made as f64;
    // What is left to do with them before a player has one: the world's form, light, the packet.
    let done: Vec<_> = (1..n - 1).flat_map(|z| (1..n - 1).map(move |x| (z * n + x) as usize)).collect();
    let each = |t: Instant| t.elapsed().as_secs_f64() * 1e3 / done.len() as f64;
    let t = Instant::now();
    let mut world: Vec<_> = done.iter().map(|&i| crate::world::pipeline::to_chunk(&protos[i], crate::world::dim::Dim::Overworld)).collect();
    let form = each(t);
    let t = Instant::now();
    for c in &mut world {
        c.extra = Default::default();
        crate::world::light::relight_chunk_standalone(c);
        c.sky.iter_mut().chain(c.block_light.iter_mut()).for_each(|l| l.normalize());
    }
    let light = each(t);
    let t = Instant::now();
    let bytes: usize = world.iter().map(|c| crate::world::JavaChunk::build(c, 4, true, 0).spliced.deflated.len()).sum();
    let packet = each(t);
    eprintln!("then the world's form {form:.3}, light {light:.3}, Java's packet {packet:.3} ({} bytes)", bytes / done.len());
    // The band's density alone, and the biome cells alone, each on a new generator.
    let g = make();
    let t = Instant::now();
    let mut heights = Vec::new();
    for &(x, z) in &chunks {
        heights.push(g.surface_tops(&mut Ctx::cached(), x, z));
    }
    let band = ms(t);
    let g = make();
    let t = Instant::now();
    for (&(x, z), tops) in chunks.iter().zip(&heights) {
        let (lo, hi) = (*tops.iter().min().unwrap(), *tops.iter().max().unwrap());
        g.noise_biomes_within(x, z, ((lo - 24).max(0) - 64) >> 2, (hi.max(127) + 64 - 64) >> 2);
    }
    let biomes = ms(t);
    eprintln!("surface chunk {whole:.3} ms and features {features:.3}; of it the height band {band:.3}, biome cells {biomes:.3}");
}

fn tree(s: &Sampler, d: usize, seen: &mut HashSet<usize>) {
    use Sampler::*;
    let p = "  ".repeat(d);
    let mut kids: Vec<&Sampler> = Vec::new();
    let name = match s {
        Const(v) => format!("Const {v}"),
        BlendAlpha => "BlendAlpha".into(),
        BlendOffset => "BlendOffset".into(),
        Noise { n, xz, y } => format!("Noise {} layers xz {xz} y {y}", n.layers.len()),
        NoiseXz { sx, sz, n, xz, y } => {
            kids.extend([&**sx, &**sz]);
            format!("NoiseXz {} layers xz {xz} y {y}", n.layers.len())
        }
        NoiseXyz { sx, sy, sz, n, .. } => {
            kids.extend([&**sx, &**sy, &**sz]);
            format!("NoiseXyz {} layers", n.layers.len())
        }
        ShiftB(n) => format!("ShiftB {}", n.layers.len()),
        Abs(i) | Square(i) | Cube(i) | Sqrt(i) | Reciprocal(i) | Negate(i) | Squeeze(i) | Log(i) | Sign(i) => {
            kids.push(i);
            match s { Abs(_) => "Abs", Square(_) => "Square", Cube(_) => "Cube", Sqrt(_) => "Sqrt", Reciprocal(_) => "Reciprocal", Negate(_) => "Negate", Squeeze(_) => "Squeeze", Log(_) => "Log", _ => "Sign" }.into()
        }
        LeakyRelu(i, f) => { kids.push(i); format!("LeakyRelu {f}") }
        ConstAdd(i, c) => { kids.push(i); format!("ConstAdd {c}") }
        ConstSub(c, i) => { kids.push(i); format!("ConstSub {c}") }
        ConstMul(i, c) => { kids.push(i); format!("ConstMul {c}") }
        ConstDiv(c, i) => { kids.push(i); format!("ConstDiv {c}") }
        ConstMin(i, c) => { kids.push(i); format!("ConstMin {c}") }
        ConstMax(i, c) => { kids.push(i); format!("ConstMax {c}") }
        Clamp(i, a, b) => { kids.push(i); format!("Clamp {a} {b}") }
        Add(l, r) => { kids.extend([&**l, &**r]); "Add".into() }
        Sub(l, r) => { kids.extend([&**l, &**r]); "Sub".into() }
        Mul(l, r) => { kids.extend([&**l, &**r]); "Mul".into() }
        Div(l, r) => { kids.extend([&**l, &**r]); "Div".into() }
        Min(l, r, _) => { kids.extend([&**l, &**r]); "Min".into() }
        Max(l, r, _) => { kids.extend([&**l, &**r]); "Max".into() }
        Lerp(a, f, g) => { kids.extend([&**a, &**f, &**g]); "Lerp".into() }
        LerpConstFirst(a, c, g) => { kids.extend([&**a, &**g]); format!("LerpConstFirst {c}") }
        LerpConstSecond(a, f, c) => { kids.extend([&**a, &**f]); format!("LerpConstSecond {c}") }
        RangeChoiceConst { input, min, max, inside, outside } => { kids.push(input); format!("RangeChoiceConst {min}..{max} {inside} {outside}") }
        RangeChoice { input, min, max, inside, outside } => { kids.extend([&**input, &**inside, &**outside]); format!("RangeChoice {min}..{max}") }
        Select1 { input, threshold, below, above } => { kids.extend([&**input, &**below, &**above]); format!("Select1 {threshold}") }
        Select { input, thresholds, samplers } => { kids.push(input); kids.extend(samplers.iter()); format!("Select {thresholds:?}") }
        Cache(id, i) => {
            if !seen.insert(*id) {
                println!("{p}Cache #{id} (above)");
                return;
            }
            kids.push(i);
            format!("Cache #{id}")
        }
        Blend(i) => { kids.push(i); "Blend".into() }
        Beardifier => "Beardifier".into(),
        UpscaleNearest { input, cell } => { kids.push(input); format!("UpscaleNearest {cell:?}") }
        Upscale { input, mode, cell, .. } => { kids.push(input); format!("Upscale {mode:?} {cell:?}") }
        SliceX(i, c) => { kids.push(i); format!("SliceX {c}") }
        SliceY(i, c) => { kids.push(i); format!("SliceY {c}") }
        SliceZ(i, c) => { kids.push(i); format!("SliceZ {c}") }
        SliceXz(i, a, c) => { kids.push(i); format!("SliceXz {a} {c}") }
        FindTopSurface { density, upper, lower, cell } => { kids.extend([&**density, &**upper]); format!("FindTopSurface {lower} {cell}") }
        Spline(sp) => {
            fn count<C>(s: &super::spline::Spline<C>) -> usize {
                match s {
                    super::spline::Spline::Const(_) => 1,
                    super::spline::Spline::Multi(m) => 1 + m.values.iter().map(count).sum::<usize>(),
                }
            }
            kids.extend(sp.coords.iter());
            format!("Spline {} nodes", count(&sp.spline))
        }
        Gradient { axis, g, from_value, factor } => format!("Gradient {axis:?} {g:?} {from_value} {factor}"),
        Distance { .. } => "Distance".into(),
        EndIslands(_) => "EndIslands".into(),
        _ => "other".into(),
    };
    println!("{p}{name}");
    for k in kids {
        tree(k, d + 1, seen);
    }
}

#[test]
#[ignore]
fn gpu_tree() {
    let g = Generator::new("overworld", Source::MultiNoise(biome::preset("overworld").unwrap()), 12345, -64, 384).unwrap();
    let mut seen = HashSet::new();
    for i in [router::FINAL_DENSITY, router::SURFACE_LEVEL, router::TEMPERATURE, router::VEGETATION, router::CONTINENTS, router::EROSION, router::DEPTH, router::RIDGES] {
        println!("== {}", router::ROUTER_FIELDS[i]);
        tree(&g.rs.router[i], 0, &mut seen);
    }
    for (i, a) in g.rs.aquifers.as_ref().unwrap().iter().enumerate() {
        println!("== aquifer {}", router::AQUIFER_FIELDS[i]);
        tree(a, 0, &mut seen);
    }
}
