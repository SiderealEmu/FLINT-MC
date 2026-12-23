
@group(0) @binding(4) var<uniform> tile: vec4<i32>;
@group(0) @binding(5) var<storage, read> jobs: array<u32>;

fn squeeze(v: f32) -> f32 {
    let c = clamp(v, -1.0, 1.0);
    return c / 2.0 - c * c * c / 24.0;
}
// One point of a noise on a grid: see `Program::noise_of` for a job's words.
fn noise_job(j: u32, at: u32) {
    if (at >= jobs[j + 6u]) { return; }
    let sy = jobs[j + 4u];
    let sz = jobs[j + 5u];
    let row = at / sy;
    var i = vec3<u32>(row / sz, at % sy, row % sz);
    if (jobs[j + 3u] == 1u) { i = vec3<u32>(i.z, i.x, 0u); }
    vals[jobs[j + 2u] + at] = noise_grid(jobs[j], jobs[j + 1u], i);
}
// The same for one whose places other values move.
fn place_job(j: u32, at: u32) {
    if (at >= jobs[j + 6u]) { return; }
    let sy = jobs[j + 4u];
    let sz = jobs[j + 5u];
    let row = at / sy;
    let bx = tile.x + bitcast<i32>(jobs[j + 9u]) + i32((row / sz) * jobs[j + 10u]);
    let bz = tile.y + bitcast<i32>(jobs[j + 11u]) + i32((row % sz) * jobs[j + 12u]);
    let scale = vec2<u32>(jobs[j + 13u], jobs[j + 14u]);
    let x = add_d(mul_d(d_of_i(bx), scale), d_of_f(vals[jobs[j + 7u] + at]));
    let z = add_d(mul_d(d_of_i(bz), scale), d_of_f(vals[jobs[j + 8u] + at]));
    vals[jobs[j + 2u] + at] = noise_point(jobs[j], jobs[j + 1u], x, z, at % sy);
}
fn curve_part(t: f32, y1: f32, y2: f32, d1: f32, d2: f32) -> f32 {
    let dy = y2 - y1;
    return mixf(t, y1, y2) + t * (1.0 - t) * mixf(t, d1 - dy, d2 + dy);
}
// A value between the eight corners around a place, in the order the CPU goes: along X, Z, Y.
fn between(at: u32, size: vec2<u32>, place: vec3<u32>, cell: vec3<u32>) -> f32 {
    let c = place / cell;
    let r = vec3<f32>(place % cell);
    let up = select(0u, 1u, cell.y > 1u);
    let o = at + c.y + (c.z + c.x * size.y) * size.x;
    let ox = o + size.x * size.y;
    let ax = r.x / f32(cell.x);
    let az = r.z / f32(cell.z);
    let bx = 1.0 - ax;
    let bz = 1.0 - az;
    let a = bz * (bx * vals[o] + ax * vals[ox]) + az * (bx * vals[o + size.x] + ax * vals[ox + size.x]);
    let b = bz * (bx * vals[o + up] + ax * vals[ox + up]) + az * (bx * vals[o + size.x + up] + ax * vals[ox + size.x + up]);
    return a + ((b - a) * (1.0 / f32(cell.y))) * r.y;
}
// Between four corners, without cells along Y (the CPU then goes along Z another way).
fn between_flat(at: u32, size: vec2<u32>, place: vec3<u32>, cell: vec3<u32>) -> f32 {
    let c = place / cell;
    let r = vec3<f32>(place % cell);
    let o = at + c.y + (c.z + c.x * size.y) * size.x;
    let ox = o + size.x * size.y;
    let ax = r.x / f32(cell.x);
    let v0 = (1.0 - ax) * vals[o] + ax * vals[ox];
    let v1 = (1.0 - ax) * vals[o + size.x] + ax * vals[ox + size.x];
    return v0 + ((v1 - v0) * (1.0 / f32(cell.z))) * r.z;
}
