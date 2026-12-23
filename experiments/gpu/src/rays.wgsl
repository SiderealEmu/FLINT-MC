// Who can see whom: for each pair, eight straight lines from an eye to the corners of a box,
// block by block through a grid of bits (1: full of something one cannot see through).

struct Pair { eye: vec4<f32>, low: vec4<f32>, high: vec4<f32> }

@group(0) @binding(0) var<storage, read> solid: array<u32>;
@group(0) @binding(1) var<storage, read> pairs: array<Pair>;
@group(0) @binding(2) var<storage, read_write> seen: array<u32>;
@group(0) @binding(3) var<uniform> size: vec4<i32>;

fn full(p: vec3<i32>) -> bool {
    let i = (p.x * size.z + p.z) * size.y + p.y;
    return (solid[i >> 5u] >> (u32(i) & 31u) & 1u) != 0u;
}

fn clear(a: vec3<f32>, b: vec3<f32>) -> bool {
    let d = b - a;
    var p = vec3<i32>(floor(a));
    let last = vec3<i32>(floor(b));
    let way = vec3<i32>(sign(d));
    let per = 1.0 / max(abs(d), vec3(1e-9));
    let into = a - floor(a);
    var next = select(into, 1.0 - into, d > vec3(0.0)) * per;
    var left = abs(last.x - p.x) + abs(last.y - p.y) + abs(last.z - p.z);
    while left > 0 {
        if next.x < next.y && next.x < next.z {
            p.x += way.x;
            next.x += per.x;
        } else if next.y < next.z {
            p.y += way.y;
            next.y += per.y;
        } else {
            p.z += way.z;
            next.z += per.z;
        }
        if any(p < vec3(0)) || any(p >= size.xyz) { return true; }
        if full(p) { return false; }
        left -= 1;
    }
    return true;
}

@compute @workgroup_size(64)
fn look(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>) {
    let i = id.x;
    if i >= u32(size.w) { return; }
    let p = pairs[i];
    var any_clear = 0u;
    for (var k = 0u; k < 8u; k++) {
        let c = select(p.low.xyz, p.high.xyz, vec3((k & 1u) != 0u, (k & 2u) != 0u, (k & 4u) != 0u));
        if clear(p.eye.xyz, c) { any_clear = 1u; break; }
    }
    seen[i] = any_clear;
}
