// What the made code calls. All numbers of the terrain formulas are 32-bit floats in vanilla
// 26.x; only the places where noise is read are 64-bit. Those come from tables where the
// points are a grid, and from the whole-number f64 below where a noise moves another's place.

@group(0) @binding(0) var<storage, read_write> vals: array<f32>;
@group(0) @binding(1) var<storage, read> perm: array<u32>;
@group(0) @binding(2) var<storage, read> axis: array<u32>;
@group(0) @binding(3) var<storage, read> layers: array<u32>;

// ---- f64 as (high, low) words, rounding half to even; no infinities, NaNs or denormals

fn mul32(a: u32, b: u32) -> vec2<u32> {
    let a0 = a & 0xffffu; let a1 = a >> 16u; let b0 = b & 0xffffu; let b1 = b >> 16u;
    let p00 = a0 * b0; let p01 = a0 * b1; let p10 = a1 * b0; let p11 = a1 * b1;
    let m = (p00 >> 16u) + (p01 & 0xffffu) + (p10 & 0xffffu);
    return vec2<u32>(p11 + (p01 >> 16u) + (p10 >> 16u) + (m >> 16u), (p00 & 0xffffu) | (m << 16u));
}
fn add64(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let lo = a.y + b.y;
    return vec2<u32>(a.x + b.x + select(0u, 1u, lo < a.y), lo);
}
fn sub64(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    return vec2<u32>(a.x - b.x - select(0u, 1u, a.y < b.y), a.y - b.y);
}
fn shl64(a: vec2<u32>, n: u32) -> vec2<u32> {
    if (n == 0u) { return a; }
    if (n >= 64u) { return vec2<u32>(0u, 0u); }
    if (n >= 32u) { return vec2<u32>(a.y << (n - 32u), 0u); }
    return vec2<u32>((a.x << n) | (a.y >> (32u - n)), a.y << n);
}
fn shr64(a: vec2<u32>, n: u32) -> vec2<u32> {
    if (n == 0u) { return a; }
    if (n >= 64u) { return vec2<u32>(0u, 0u); }
    if (n >= 32u) { return vec2<u32>(0u, a.x >> (n - 32u)); }
    return vec2<u32>(a.x >> n, (a.y >> n) | (a.x << (32u - n)));
}
// Shifted right, with the lowest bit set if any bit fell off.
fn shr64s(a: vec2<u32>, n: u32) -> vec2<u32> {
    let r = shr64(a, n);
    let back = shl64(r, n);
    let lost = n >= 64u && any(a != vec2<u32>(0u)) || n < 64u && any(back != a);
    return vec2<u32>(r.x, r.y | select(0u, 1u, lost));
}
fn clz64(a: vec2<u32>) -> u32 {
    if (a.x != 0u) { return countLeadingZeros(a.x); }
    return 32u + countLeadingZeros(a.y);
}
// The f64 of m * 2^(e - 1086) for m with its top bit set (e: biased exponent of the top bit).
fn pack64(sign: u32, e: i32, m: vec2<u32>) -> vec2<u32> {
    var r = shr64(m, 11u);
    let rest = m.y & 0x7ffu;
    if (rest > 0x400u || rest == 0x400u && (r.y & 1u) == 1u) { r = add64(r, vec2<u32>(0u, 1u)); }
    // (A carry out of the mantissa makes the exponent one more, as it should.)
    return vec2<u32>(sign | ((u32(e - 1) << 20u) + r.x), r.y);
}
fn mant64(a: vec2<u32>) -> vec2<u32> { return vec2<u32>((a.x & 0xfffffu) | 0x100000u, a.y); }
fn mul_d(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    if ((a.x << 1u) == 0u && a.y == 0u) { return a; }
    let sign = (a.x ^ b.x) & 0x80000000u;
    let x = shl64(mant64(a), 11u);
    let y = shl64(mant64(b), 11u);
    let ll = mul32(x.y, y.y); let lh = mul32(x.y, y.x); let hl = mul32(x.x, y.y); let hh = mul32(x.x, y.x);
    let mid = add64(vec2<u32>(0u, ll.x), vec2<u32>(0u, lh.y));
    let mid2 = add64(mid, vec2<u32>(0u, hl.y));
    var h = add64(hh, vec2<u32>(0u, lh.x));
    h = add64(h, vec2<u32>(0u, hl.x));
    h = add64(h, vec2<u32>(0u, mid2.x));
    var low = vec2<u32>(mid2.y, ll.y);
    var e = i32((a.x >> 20u) & 0x7ffu) + i32((b.x >> 20u) & 0x7ffu) - 1022;
    if ((h.x & 0x80000000u) == 0u) {
        h = vec2<u32>((h.x << 1u) | (h.y >> 31u), (h.y << 1u) | (low.x >> 31u));
        low = shl64(low, 1u);
        e = e - 1;
    }
    if (any(low != vec2<u32>(0u))) { h.y = h.y | 1u; }
    return pack64(sign, e, h);
}
fn add_d(a0: vec2<u32>, b0: vec2<u32>) -> vec2<u32> {
    var a = a0; var b = b0;
    let ma = a.x & 0x7fffffffu; let mb = b.x & 0x7fffffffu;
    if (mb > ma || mb == ma && b.y > a.y) { let t = a; a = b; b = t; }
    if ((b.x << 1u) == 0u && b.y == 0u) { return a; }
    let ea = i32((a.x >> 20u) & 0x7ffu);
    let eb = i32((b.x >> 20u) & 0x7ffu);
    let x = shl64(mant64(a), 10u);
    let y = shr64s(shl64(mant64(b), 10u), u32(ea - eb));
    var m: vec2<u32>;
    if (((a.x ^ b.x) & 0x80000000u) == 0u) { m = add64(x, y); } else { m = sub64(x, y); }
    if (all(m == vec2<u32>(0u))) { return m; }
    let z = clz64(m);
    return pack64(a.x & 0x80000000u, ea + 1 - i32(z), shl64(m, z));
}
fn d_of_i(v: i32) -> vec2<u32> {
    if (v == 0) { return vec2<u32>(0u); }
    let m = vec2<u32>(u32(abs(v)), 0u);
    let z = countLeadingZeros(m.x);
    return pack64(select(0u, 0x80000000u, v < 0), 1023 + 31 - i32(z), shl64(m, z));
}
fn d_of_f(v: f32) -> vec2<u32> {
    let b = bitcast<u32>(v);
    let e = (b >> 23u) & 0xffu;
    if (e == 0u) { return vec2<u32>(0u); }
    return vec2<u32>((b & 0x80000000u) | ((e + 896u) << 20u) | ((b & 0x7fffffu) >> 3u), b << 29u);
}
fn scale_d(a: vec2<u32>, k: i32) -> vec2<u32> {
    if ((a.x << 1u) == 0u && a.y == 0u) { return a; }
    return vec2<u32>(a.x + (u32(k) << 20u), a.y);
}
// f / 2^64 rounded to f32.
fn f_of_fraction(f: vec2<u32>) -> f32 {
    if (all(f == vec2<u32>(0u))) { return 0.0; }
    let z = clz64(f);
    let m = shl64(f, z);
    var r = m.x >> 8u;
    let rest = m.x & 0xffu;
    let low = m.y != 0u;
    if (rest > 0x80u || rest == 0x80u && (low || (r & 1u) == 1u)) { r = r + 1u; }
    return bitcast<f32>(((125u - z) << 23u) + r);
}
struct Place { cube: i32, at: f32 }
// The whole number below a value, and how far above it the value is.
fn split_d(a: vec2<u32>) -> Place {
    if ((a.x << 1u) == 0u && a.y == 0u) { return Place(0, 0.0); }
    let e = i32((a.x >> 20u) & 0x7ffu) - 1023;
    let m = shl64(mant64(a), 11u);
    var whole = 0u;
    var f: vec2<u32>;
    if (e >= 0) {
        whole = m.x >> u32(31 - e);
        f = shl64(m, u32(e + 1));
    } else {
        f = shr64s(m, u32(-e - 1));
    }
    if ((a.x & 0x80000000u) == 0u) { return Place(i32(whole), f_of_fraction(f)); }
    if (all(f == vec2<u32>(0u))) { return Place(-i32(whole), 0.0); }
    return Place(-i32(whole) - 1, f_of_fraction(sub64(vec2<u32>(0u), f)));
}

// ---- noise

fn p(at: u32, i: i32) -> i32 {
    let k = u32(i) & 0xffu;
    return i32((perm[at + (k >> 2u)] >> ((k & 3u) * 8u)) & 0xffu);
}
const GX = array<f32, 16>(1., -1., 1., -1., 1., -1., 1., -1., 0., 0., 0., 0., 1., 0., -1., 0.);
const GY = array<f32, 16>(1., 1., -1., -1., 0., 0., 0., 0., 1., -1., 1., -1., 1., -1., 1., -1.);
const GZ = array<f32, 16>(0., 0., 0., 0., 1., 1., -1., -1., 1., 1., -1., -1., 0., 1., 0., -1.);
fn smooth5(x: f32) -> f32 { return x * x * x * (x * (x * 6.0 - 15.0) + 10.0); }
fn mixf(a: f32, x: f32, y: f32) -> f32 { return x + a * (y - x); }

struct Axis1 { cube: i32, at: f32, ease: f32 }
fn axis_at(i: u32) -> Axis1 {
    return Axis1(bitcast<i32>(axis[i]), bitcast<f32>(axis[i + 1u]), bitcast<f32>(axis[i + 2u]));
}

fn cube_hash(at: u32, x: i32, y: i32, z: i32) -> array<vec4<i32>, 2> {
    let x0 = p(at, x); let x1 = p(at, x + 1);
    let a = p(at, x0 + y); let b = p(at, x0 + y + 1);
    let c = p(at, x1 + y); let d = p(at, x1 + y + 1);
    // Corners in the order (y0, z0), (y1, z0), (y0, z1), (y1, z1) at the lower X, then the higher.
    return array<vec4<i32>, 2>(
        vec4<i32>(p(at, a + z), p(at, b + z), p(at, a + z + 1), p(at, b + z + 1)) & vec4<i32>(15),
        vec4<i32>(p(at, c + z), p(at, d + z), p(at, c + z + 1), p(at, d + z + 1)) & vec4<i32>(15));
}

// One octave as the grid path of vanilla rounds it.
fn perlin_grid(at: u32, x: Axis1, y: Axis1, z: Axis1) -> f32 {
    let h = cube_hash(at, x.cube, y.cube, z.cube);
    let gx0 = vec4<f32>(GX[h[0].x], GX[h[0].y], GX[h[0].z], GX[h[0].w]);
    let gy0 = vec4<f32>(GY[h[0].x], GY[h[0].y], GY[h[0].z], GY[h[0].w]);
    let gz0 = vec4<f32>(GZ[h[0].x], GZ[h[0].y], GZ[h[0].z], GZ[h[0].w]);
    let gx1 = vec4<f32>(GX[h[1].x], GX[h[1].y], GX[h[1].z], GX[h[1].w]);
    let gy1 = vec4<f32>(GY[h[1].x], GY[h[1].y], GY[h[1].z], GY[h[1].w]);
    let gz1 = vec4<f32>(GZ[h[1].x], GZ[h[1].y], GZ[h[1].z], GZ[h[1].w]);
    let vy = vec4<f32>(y.at, y.at - 1.0, y.at, y.at - 1.0);
    let vz = vec4<f32>(z.at, z.at, z.at - 1.0, z.at - 1.0);
    let low = (gx0 * x.at + gz0 * vz) + gy0 * vy;
    let high = (gx1 * (x.at - 1.0) + gz1 * vz) + gy1 * vy;
    let c = low + x.ease * (high - low);
    return mixf(z.ease, mixf(y.ease, c.x, c.y), mixf(y.ease, c.z, c.w));
}

// One octave as the path for single points rounds it.
fn perlin_point(at: u32, x: Place, y: Place, z: Place) -> f32 {
    let h = cube_hash(at, x.cube, y.cube, z.cube);
    let gx0 = vec4<f32>(GX[h[0].x], GX[h[0].y], GX[h[0].z], GX[h[0].w]);
    let gy0 = vec4<f32>(GY[h[0].x], GY[h[0].y], GY[h[0].z], GY[h[0].w]);
    let gz0 = vec4<f32>(GZ[h[0].x], GZ[h[0].y], GZ[h[0].z], GZ[h[0].w]);
    let gx1 = vec4<f32>(GX[h[1].x], GX[h[1].y], GX[h[1].z], GX[h[1].w]);
    let gy1 = vec4<f32>(GY[h[1].x], GY[h[1].y], GY[h[1].z], GY[h[1].w]);
    let gz1 = vec4<f32>(GZ[h[1].x], GZ[h[1].y], GZ[h[1].z], GZ[h[1].w]);
    let vy = vec4<f32>(y.at, y.at - 1.0, y.at, y.at - 1.0);
    let vz = vec4<f32>(z.at, z.at, z.at - 1.0, z.at - 1.0);
    let low = (gx0 * x.at + gy0 * vy) + gz0 * vz;
    let high = (gx1 * (x.at - 1.0) + gy1 * vy) + gz1 * vz;
    let c = low + smooth5(x.at) * (high - low);
    let ey = smooth5(y.at);
    return mixf(smooth5(z.at), mixf(ey, c.x, c.y), mixf(ey, c.z, c.w));
}

// Layer: 0 permutations, 1 amplitude, 2..4 tables of X, Y, Z; 5 power of two of the
// frequency, 6 whether the second stack's factor is in it, 7..8 and 9..10 the offsets in X, Z.
const LAYER = 11u;

fn noise_grid(first: u32, n: u32, i: vec3<u32>) -> f32 {
    var v = 0.0;
    for (var k = first; k < first + n * LAYER; k = k + LAYER) {
        v = v + bitcast<f32>(layers[k + 1u])
            * perlin_grid(layers[k], axis_at(layers[k + 2u] + i.x * 3u), axis_at(layers[k + 3u] + i.y * 3u), axis_at(layers[k + 4u] + i.z * 3u));
    }
    return v;
}

const SECOND = vec2<u32>(SECOND_HI, SECOND_LO);

// At (x, z) as f64 values, the height from the table.
fn noise_point(first: u32, n: u32, x: vec2<u32>, z: vec2<u32>, iy: u32) -> f32 {
    let x2 = mul_d(x, SECOND);
    let z2 = mul_d(z, SECOND);
    var v = 0.0;
    for (var k = first; k < first + n * LAYER; k = k + LAYER) {
        let e = bitcast<i32>(layers[k + 5u]);
        let two = layers[k + 6u] == 1u;
        let px = split_d(add_d(scale_d(select(x, x2, two), e), vec2<u32>(layers[k + 7u], layers[k + 8u])));
        let pz = split_d(add_d(scale_d(select(z, z2, two), e), vec2<u32>(layers[k + 9u], layers[k + 10u])));
        let y = axis_at(layers[k + 3u] + iy * 3u);
        v = v + bitcast<f32>(layers[k + 1u]) * perlin_point(layers[k], px, Place(y.cube, y.at), pz);
    }
    return v;
}
