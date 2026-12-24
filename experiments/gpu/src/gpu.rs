//! Running a `Program` through wgpu: Vulkan, Metal or Direct3D 12, whatever the machine has.

use crate::formula::{LAYER, Layer, Program, Tables};
use std::collections::VecDeque;
use std::ops::Range;
use std::sync::mpsc;
use std::time::Instant;

pub struct Gpu {
    pub info: wgpu::AdapterInfo,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

pub struct Ready {
    layout: wgpu::BindGroupLayout,
    /// In the order they run.
    pipelines: Vec<(wgpu::ComputePipeline, [u32; 3])>,
    perm: wgpu::Buffer,
    layers: wgpu::Buffer,
    jobs: wgpu::Buffer,
}

/// The buffers of one tile under way.
struct Slot {
    group: wgpu::BindGroup,
    vals: wgpu::Buffer,
    axis: wgpu::Buffer,
    tile: wgpu::Buffer,
    back: wgpu::Buffer,
}

const SECOND: f64 = 1.0181268882175227;

/// `GradientNoise.wrap`.
fn wrap(x: f64) -> f64 {
    if x.abs() < 16777215.0 { x } else { x - (x / 3.3554432E7 + 0.5).floor() * 3.3554432E7 }
}

fn smooth(x: f32) -> f32 {
    x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}

/// The noise cube a place is in, where in it, and that place eased: as `Perlin::add_to_volume`.
fn put(out: &mut [u32], at: f64, l: &Layer, a: usize) {
    let v = wrap(at) + l.off[a];
    let cube = v.floor();
    let r = v - cube;
    let (seen, r) = match (a, l.fudge) {
        (1, Some(scale)) => {
            let limit = if at >= 0.0 && at < r { at } else { r };
            ((r - (limit / scale + 1.0E-7f32 as f64).floor() * scale) as f32, r as f32)
        }
        _ => (r as f32, r as f32),
    };
    out[0] = cube as i32 as u32;
    out[1] = seen.to_bits();
    out[2] = smooth(r).to_bits();
}

/// The tables for a tile whose corner is this block.
fn fill(p: &Program, corner: [i32; 2], out: &mut [u32]) {
    for t in &p.tables {
        let Tables { grid: g, xz, y, .. } = *t;
        let [nx, ny, nz] = t.counts();
        let mut o = t.axis;
        let block = |a: usize, i: usize| g.from[a] + i as i32 * g.step[a] + [corner[0], 0, corner[1]][a];
        for l in &p.noises[t.noise] {
            let mut row = |n: usize, a: usize, at: &dyn Fn(usize) -> f64| {
                for i in 0..n {
                    put(&mut out[o..o + 3], at(i), l, a);
                    o += 3;
                }
            };
            let (h, v) = (xz * l.freq, y * l.freq);
            if t.turned {
                row(nx, 0, &|i| block(2, i) as f64 * h);
                row(ny, 1, &|i| block(0, i) as f64 * v);
                row(nz, 2, &|_| 0.0);
            } else if t.only_y {
                row(ny, 1, &|i| block(1, i) as f64 * y * l.freq);
            } else {
                row(nx, 0, &|i| block(0, i) as f64 * h);
                row(ny, 1, &|i| block(1, i) as f64 * v);
                row(nz, 2, &|i| block(2, i) as f64 * h);
            }
        }
    }
}

/// Says of every sum and product that it must be rounded for itself: without that a driver may
/// join a product and a sum into one step (rounded once), and the last bit comes out another.
fn no_contraction(words: Vec<u32>) -> Vec<u32> {
    let (mut i, mut first, mut ids) = (5, None, Vec::new());
    while i < words.len() {
        let (len, op) = ((words[i] >> 16) as usize, words[i] & 0xffff);
        if op == 71 && first.is_none() {
            first = Some(i);
        }
        // FNegate, FAdd, FSub, FMul, FDiv, VectorTimesScalar
        if matches!(op, 127 | 129 | 131 | 133 | 136 | 142) {
            ids.push(words[i + 2]);
        }
        i += len;
    }
    let first = first.unwrap();
    let mut out = words[..first].to_vec();
    out.extend(ids.iter().flat_map(|id| [3 << 16 | 71, *id, 42]));
    out.extend(&words[first..]);
    out
}

impl Gpu {
    pub fn new() -> Gpu {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).expect("no GPU");
        let limits = adapter.limits();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_features: wgpu::Features::PASSTHROUGH_SHADERS & adapter.features(),
            required_limits: limits,
            experimental_features: unsafe { wgpu::ExperimentalFeatures::enabled() },
            memory_hints: wgpu::MemoryHints::Performance,
            ..Default::default()
        }))
        .expect("no device");
        Gpu { info: adapter.get_info(), device, queue }
    }

    fn buffer(&self, bytes: usize, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: bytes.max(16) as u64, usage, mapped_at_creation: false })
    }

    /// The shader as wgpu makes it, or with every operation rounded for itself.
    fn module(&self, sizes: &[(u32, u32, u32)], code: &str, exact: bool) -> wgpu::ShaderModule {
        let plain = || self.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(code.into()) });
        if !exact {
            return plain();
        }
        let module = naga::front::wgsl::parse_str(code).unwrap_or_else(|e| panic!("{}", e.emit_to_string(code)));
        let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module).unwrap_or_else(|e| panic!("{e:?}"));
        let checks = naga::proc::BoundsCheckPolicies::default();
        let entry_points: Vec<_> = sizes.iter().enumerate().map(|(i, s)| wgpu::PassthroughShaderEntryPoint { name: format!("step{i}s").into(), workgroup_size: *s }).collect();
        let mut d = wgpu::ShaderModuleDescriptorPassthrough { label: None, entry_points: entry_points.into(), ..Default::default() };
        match self.info.backend {
            wgpu::Backend::Vulkan => {
                let mut o = naga::back::spv::Options { bounds_check_policies: checks, lang_version: (1, 3), ..Default::default() };
                o.flags = naga::back::spv::WriterFlags::empty();
                d.spirv = Some(no_contraction(naga::back::spv::write_vec(&module, &info, &o, None).unwrap()).into());
            }
            wgpu::Backend::Metal => {
                let slot = |i: u8, mutable| naga::back::msl::BindTarget { buffer: Some(i), mutable, ..Default::default() };
                let resources: naga::back::msl::BindingMap =
                    (0..6).map(|b| (naga::ResourceBinding { group: 0, binding: b }, slot(b as u8, b == 0))).collect();
                let e = naga::back::msl::EntryPointResources { resources, sizes_buffer: Some(6), ..Default::default() };
                let o = naga::back::msl::Options {
                    lang_version: (3, 0),
                    per_entry_point_map: (0..sizes.len()).map(|i| (format!("step{i}s"), e.clone())).collect(),
                    bounds_check_policies: checks,
                    zero_initialize_workgroup_memory: false,
                    force_loop_bounding: false,
                    ..Default::default()
                };
                let (msl, _) = naga::back::msl::write_string(&module, &info, &o, &Default::default()).unwrap();
                d.msl = Some(format!("#pragma METAL fp math_mode(safe)\n#pragma METAL fp contract(off)\n{msl}").into());
            }
            _ => return plain(),
        }
        unsafe { self.device.create_shader_module_passthrough(d) }
    }

    pub fn build(&self, p: &Program, exact: bool) -> Ready {
        let steps = p.steps();
        let (code, jobs) = p.wgsl(&steps);
        let sizes: Vec<_> = steps.iter().map(|s| if s.moved.is_some() { (64, 1, 1) } else { (4, 4, 4) }).collect();
        if let Ok(path) = std::env::var("GPU_WGSL") {
            std::fs::write(path, &code).unwrap();
        }
        let module = self.module(&sizes, &code, exact);
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let read = wgpu::BufferBindingType::Storage { read_only: true };
        let entries = [entry(0, wgpu::BufferBindingType::Storage { read_only: false }), entry(1, read), entry(2, read), entry(3, read), entry(4, wgpu::BufferBindingType::Uniform), entry(5, read)];
        let layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries });
        let whole = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let slow = std::env::var("GPU_BUILD_TIMES").is_ok();
        let make = |(i, step): (usize, &crate::formula::Step)| {
            let name = format!("step{i}s");
            let t = Instant::now();
            let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: Some(&whole),
                module: &module,
                entry_point: Some(&name),
                compilation_options: wgpu::PipelineCompilationOptions { zero_initialize_workgroup_memory: false, ..Default::default() },
                cache: None,
            });
            if slow {
                eprintln!("{name}: {:?}, {} noises, {:?} points", t.elapsed(), step.moved.map_or(0, |_| step.passes.len()), p.passes[step.passes[0]].grid.size);
            }
            (pipeline, p.groups(step))
        };
        let pipelines = steps.iter().enumerate().map(make).collect();
        // Each octave's 256 numbers, four to a word.
        let starts: Vec<usize> = p.noises.iter().scan(0, |at, n| Some(std::mem::replace(at, *at + n.len()))).collect();
        let perms: Vec<u8> = p.noises.iter().flatten().flat_map(|l| l.perms.iter().copied()).collect();
        let mut layers = vec![0u32; p.layers.max(1)];
        for t in &p.tables {
            let [nx, ny, nz] = t.counts();
            for (k, l) in p.noises[t.noise].iter().enumerate() {
                let o = &mut layers[t.layers + k * LAYER..][..LAYER];
                let axis = t.axis + k * (nx + ny + nz) * 3;
                let second = l.freq.log2().fract() != 0.0;
                let e = (if second { l.freq / SECOND } else { l.freq }).log2().round() as i32;
                assert_eq!(l.freq, 2f64.powi(e) * if second { SECOND } else { 1.0 });
                let (ox, oz) = (l.off[0].to_bits(), l.off[2].to_bits());
                // (`ShiftB` is four times its noise, taken octave by octave.)
                let amp = if t.turned { 4.0 * l.amp } else { l.amp };
                o[..5].copy_from_slice(&[((starts[t.noise] + k) * 64) as u32, amp.to_bits(), axis as u32, (axis + nx * 3) as u32, (axis + (nx + ny) * 3) as u32]);
                o[5..].copy_from_slice(&[e as u32, second as u32, (ox >> 32) as u32, ox as u32, (oz >> 32) as u32, oz as u32]);
            }
        }
        let fixed = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        let perm = self.buffer(perms.len(), fixed);
        self.queue.write_buffer(&perm, 0, &perms);
        let lay = self.buffer(layers.len() * 4, fixed);
        self.queue.write_buffer(&lay, 0, bytemuck::cast_slice(&layers));
        let jobs_buffer = self.buffer(jobs.len() * 4, fixed);
        self.queue.write_buffer(&jobs_buffer, 0, bytemuck::cast_slice(&jobs));
        Ready { layout, pipelines, perm, layers: lay, jobs: jobs_buffer }
    }
}

impl Ready {
    fn slot(&self, gpu: &Gpu, p: &Program, back: usize) -> Slot {
        use wgpu::BufferUsages as U;
        let vals = gpu.buffer(p.vals * 4, U::STORAGE | U::COPY_SRC);
        let axis = gpu.buffer(p.axis * 4, U::STORAGE | U::COPY_DST);
        let tile = gpu.buffer(16, U::UNIFORM | U::COPY_DST);
        let back = gpu.buffer(back * 4, U::MAP_READ | U::COPY_DST);
        let entries: Vec<_> = [&vals, &self.perm, &axis, &self.layers, &tile, &self.jobs].iter().enumerate().map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() }).collect();
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.layout, entries: &entries });
        Slot { group, vals, axis, tile, back }
    }

    /// Sends a tile (its corner in chunks) off; the receiver hears when it can be read.
    fn send(&self, gpu: &Gpu, p: &Program, s: &Slot, at: [i32; 2], back: &Range<usize>, axis: &mut [u32]) -> (wgpu::SubmissionIndex, mpsc::Receiver<()>) {
        let corner = at.map(|c| c * 16);
        fill(p, corner, axis);
        gpu.queue.write_buffer(&s.axis, 0, bytemuck::cast_slice(axis));
        gpu.queue.write_buffer(&s.tile, 0, bytemuck::cast_slice(&[corner[0], corner[1], 0, 0]));
        let mut e = gpu.device.create_command_encoder(&Default::default());
        {
            let mut c = e.begin_compute_pass(&Default::default());
            c.set_bind_group(0, &s.group, &[]);
            for (pipeline, [x, y, z]) in &self.pipelines {
                c.set_pipeline(pipeline);
                c.dispatch_workgroups(*x, *y, *z);
            }
        }
        e.copy_buffer_to_buffer(&s.vals, back.start as u64 * 4, &s.back, 0, back.len() as u64 * 4);
        let sent = gpu.queue.submit([e.finish()]).expect("the GPU is gone");
        let (tx, rx) = mpsc::channel();
        s.back.map_async(wgpu::MapMode::Read, .., move |r| {
            r.unwrap();
            let _ = tx.send(());
        });
        (sent, rx)
    }

    fn take(&self, gpu: &Gpu, s: &Slot, sent: (wgpu::SubmissionIndex, mpsc::Receiver<()>), out: &mut Vec<f32>) -> f64 {
        gpu.device.poll(wgpu::PollType::Wait { submission_index: Some(sent.0), timeout: None }).unwrap();
        sent.1.recv().unwrap();
        let t = Instant::now();
        out.clear();
        out.extend_from_slice(bytemuck::cast_slice(&s.back.get_mapped_range(..).unwrap()));
        s.back.unmap();
        t.elapsed().as_secs_f64()
    }

    /// One tile: the values asked for, and the ms it took.
    pub fn run(&self, gpu: &Gpu, p: &Program, at: [i32; 2], back: Range<usize>) -> (Vec<f32>, f64) {
        let s = self.slot(gpu, p, back.len());
        let mut out = Vec::new();
        let t = Instant::now();
        let sent = self.send(gpu, p, &s, at, &back, &mut vec![0; p.axis]);
        self.take(gpu, &s, sent, &mut out);
        (out, t.elapsed().as_secs_f64() * 1e3)
    }

    /// Tiles one after another, each waited for: the median ms from asking to having.
    pub fn latency(&self, gpu: &Gpu, p: &Program, at: &[[i32; 2]], back: Range<usize>) -> f64 {
        let s = self.slot(gpu, p, back.len());
        let (mut out, mut axis) = (Vec::new(), vec![0; p.axis]);
        let mut ms: Vec<f64> = at
            .iter()
            .map(|at| {
                let t = Instant::now();
                let sent = self.send(gpu, p, &s, *at, &back, &mut axis);
                self.take(gpu, &s, sent, &mut out);
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        ms[ms.len() / 2]
    }

    /// Three tiles under way at all times for some seconds: chunks made, seconds, and how many
    /// of those this thread was busy.
    pub fn stream(&self, gpu: &Gpu, p: &Program, at: impl Fn(i32) -> [i32; 2], back: Range<usize>, chunks: i32, secs: f64) -> (u64, f64, f64) {
        let slots: Vec<Slot> = (0..3).map(|_| self.slot(gpu, p, back.len())).collect();
        let (mut out, mut axis) = (Vec::new(), vec![0; p.axis]);
        let (mut busy, mut done) = (0.0, 0u64);
        let mut under_way = VecDeque::new();
        let start = Instant::now();
        let mut i = 0;
        loop {
            let more = start.elapsed().as_secs_f64() < secs;
            if under_way.len() == slots.len() || !more {
                let Some((k, sent)) = under_way.pop_front() else { break };
                busy += self.take(gpu, &slots[k as usize % 3], sent, &mut out);
                done += chunks as u64;
            }
            if more {
                let t = Instant::now();
                let sent = self.send(gpu, p, &slots[i as usize % 3], at(i), &back, &mut axis);
                busy += t.elapsed().as_secs_f64();
                under_way.push_back((i, sent));
                i += 1;
            }
        }
        (done, start.elapsed().as_secs_f64(), busy)
    }
}

/// The kernel of `rays`, with the land it looks through.
pub struct Looker {
    pipeline: wgpu::ComputePipeline,
    group: wgpu::BindGroup,
    pairs: wgpu::Buffer,
    seen: wgpu::Buffer,
    size: wgpu::Buffer,
    back: wgpu::Buffer,
}

impl Gpu {
    pub fn looker(&self, land: &[u32], pairs: usize) -> Looker {
        use wgpu::BufferUsages as U;
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(include_str!("rays.wgsl").into()) });
        let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: None, layout: None, module: &module, entry_point: Some("look"), compilation_options: Default::default(), cache: None });
        let solid = self.buffer(land.len() * 4, U::STORAGE | U::COPY_DST);
        self.queue.write_buffer(&solid, 0, bytemuck::cast_slice(land));
        let from = self.buffer(pairs * 48, U::STORAGE | U::COPY_DST);
        let seen = self.buffer(pairs * 4, U::STORAGE | U::COPY_SRC);
        let size = self.buffer(16, U::UNIFORM | U::COPY_DST);
        let back = self.buffer(pairs * 4, U::MAP_READ | U::COPY_DST);
        let entries: Vec<_> = [&solid, &from, &seen, &size].iter().enumerate().map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() }).collect();
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &pipeline.get_bind_group_layout(0), entries: &entries });
        Looker { pipeline, group, pairs: from, seen, size, back }
    }
}

impl Looker {
    /// Every pair (12 numbers each): 1 where the one sees the other.
    pub fn run(&self, gpu: &Gpu, size: [i32; 4], pairs: &[u8]) -> Vec<u32> {
        gpu.queue.write_buffer(&self.size, 0, bytemuck::cast_slice(&size));
        gpu.queue.write_buffer(&self.pairs, 0, pairs);
        let mut e = gpu.device.create_command_encoder(&Default::default());
        {
            let mut c = e.begin_compute_pass(&Default::default());
            c.set_bind_group(0, &self.group, &[]);
            c.set_pipeline(&self.pipeline);
            c.dispatch_workgroups((size[3] as u32).div_ceil(64), 1, 1);
        }
        let bytes = size[3] as u64 * 4;
        e.copy_buffer_to_buffer(&self.seen, 0, &self.back, 0, bytes);
        let sent = gpu.queue.submit([e.finish()]).expect("the GPU is gone");
        self.back.map_async(wgpu::MapMode::Read, ..bytes, |r| r.unwrap());
        gpu.device.poll(wgpu::PollType::Wait { submission_index: Some(sent), timeout: None }).unwrap();
        let out = bytemuck::cast_slice(&self.back.get_mapped_range(..bytes).unwrap()).to_vec();
        self.back.unmap();
        out
    }
}
