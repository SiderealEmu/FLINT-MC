//! A display entity's transformation as vanilla stores it: a translation, a rotation, a
//! scale and a second rotation (`com.mojang.math.Transformation`).
//!
//! Data may give it in that form or as a 4x4 matrix; a matrix is taken apart the way
//! vanilla does it (`MatrixUtil.svdDecompose`: five Jacobi sweeps, then three Givens
//! rotations), in single precision and in the same order of operations, so that what
//! `/data get` shows afterwards is what vanilla shows. The matrix and quaternion helpers
//! follow JOML 1.10.9, which the game uses (`fma` there is a plain multiply and add).

use crate::nbt::{Compound, Tag};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transformation {
    pub translation: [f32; 3],
    /// x, y, z, w.
    pub left: [f32; 4],
    pub scale: [f32; 3],
    pub right: [f32; 4],
}

pub const IDENTITY: Transformation = Transformation { translation: [0.0; 3], left: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], right: [0.0, 0.0, 0.0, 1.0] };

/// So many floats; of too many the first count.
fn floats<const N: usize>(t: &Tag) -> Option<[f32; N]> {
    crate::game::codec::floats(t, N).val?.try_into().ok()
}

/// `Quaternionf.normalize` (a zero quaternion turns into NaNs, as in vanilla).
fn normalize(q: [f32; 4]) -> [f32; 4] {
    let inv = 1.0 / (q[0] * q[0] + (q[1] * q[1] + (q[2] * q[2] + q[3] * q[3]))).sqrt();
    [q[0] * inv, q[1] * inv, q[2] * inv, q[3] * inv]
}

/// JOML `Math.cosFromSin`.
fn cos_from_sin(sin: f32, angle: f32) -> f32 {
    use std::f32::consts::PI;
    let cos = (1.0 - sin * sin).sqrt();
    let a = angle + PI / 2.0;
    let mut b = a - ((a / (PI * 2.0)) as i32) as f32 * (PI * 2.0);
    if (b as f64) < 0.0 {
        b += PI * 2.0;
    }
    if b >= PI { -cos } else { cos }
}

/// `ExtraCodecs.QUATERNIONF`: four numbers (normalised), or an angle about an axis.
fn quat(t: &Tag) -> Option<[f32; 4]> {
    let Tag::Compound(c) = t else { return floats(t).map(normalize) };
    let angle = c.get("angle")?.as_f64()? as f32;
    let axis: [f32; 3] = floats(c.get("axis")?)?;
    // `new AxisAngle4f(angle, axis)`, then `new Quaternionf(axisAngle)`.
    const TAU: f32 = (std::f64::consts::PI * 2.0) as f32;
    let angle = (if (angle as f64) < 0.0 { TAU + angle % TAU } else { angle }) % TAU;
    let sin = ((angle * 0.5) as f64).sin() as f32;
    let cos = cos_from_sin(sin, angle * 0.5);
    Some([axis[0] * sin, axis[1] * sin, axis[2] * sin, cos])
}

/// `Transformation.EXTENDED_CODEC`: the four parts, or a matrix of 16 numbers in rows.
/// None when it is neither (the entity then keeps the identity).
pub fn read(t: &Tag) -> Option<Transformation> {
    if let Tag::Compound(c) = t {
        return Some(Transformation {
            translation: floats(c.get("translation")?)?,
            left: quat(c.get("left_rotation")?)?,
            scale: floats(c.get("scale")?)?,
            right: quat(c.get("right_rotation")?)?,
        });
    }
    let v: [f32; 16] = floats(t)?;
    // `setRowColumn(i >> 2, i & 3)`: m[column][row].
    let mut m = [[0.0f32; 4]; 4];
    for (i, &x) in v.iter().enumerate() {
        m[i & 3][i >> 2] = x;
    }
    Some(decompose(&m))
}

/// What `read` makes of `t` written down with some of its four parts put in the place of what they were. None when it
/// makes nothing of it, and when a part is a compound, which would merge with what is there.
pub fn change(t: &Transformation, parts: &Compound) -> Option<Transformation> {
    let mut t = Transformation { left: normalize(t.left), right: normalize(t.right), ..*t };
    for (k, v) in &parts.0 {
        match k.as_str() {
            _ if matches!(v, Tag::Compound(_)) => return None,
            "translation" => t.translation = floats(v)?,
            "left_rotation" => t.left = quat(v)?,
            "scale" => t.scale = floats(v)?,
            "right_rotation" => t.right = quat(v)?,
            _ => {}
        }
    }
    Some(t)
}

pub fn write(t: &Transformation) -> Compound {
    let list = |v: &[f32]| Tag::List(5, v.iter().map(|&x| Tag::Float(x)).collect());
    let mut c = Compound::new();
    c.insert("translation", list(&t.translation));
    c.insert("left_rotation", list(&t.left));
    c.insert("scale", list(&t.scale));
    c.insert("right_rotation", list(&t.right));
    c
}

/// JOML `Matrix3f`: `m[column][row]`.
#[derive(Clone, Copy)]
struct M3([[f32; 3]; 3]);

impl M3 {
    /// `this.mul(right)`.
    fn mul(&self, r: &M3) -> M3 {
        let a = &self.0;
        let b = &r.0;
        let mut o = [[0.0f32; 3]; 3];
        for c in 0..3 {
            for row in 0..3 {
                o[c][row] = a[0][row] * b[c][0] + (a[1][row] * b[c][1] + a[2][row] * b[c][2]);
            }
        }
        M3(o)
    }
    fn transpose(&self) -> M3 {
        let a = &self.0;
        M3([[a[0][0], a[1][0], a[2][0]], [a[0][1], a[1][1], a[2][1]], [a[0][2], a[1][2], a[2][2]]])
    }
    /// `this.rotate(quat)`.
    fn rotate(&self, q: [f32; 4]) -> M3 {
        let [x, y, z, w] = q;
        let (w2, x2, y2, z2) = (w * w, x * x, y * y, z * z);
        let zw = z * w;
        let dzw = zw + zw;
        let xy = x * y;
        let dxy = xy + xy;
        let xz = x * z;
        let dxz = xz + xz;
        let yw = y * w;
        let dyw = yw + yw;
        let yz = y * z;
        let dyz = yz + yz;
        let xw = x * w;
        let dxw = xw + xw;
        let r = [[w2 + x2 - z2 - y2, dxy + dzw, dxz - dyw], [dxy - dzw, y2 - z2 + w2 - x2, dyz + dxw], [dyw + dxz, dyz - dxw, z2 - y2 - x2 + w2]];
        let a = &self.0;
        let mut o = [[0.0f32; 3]; 3];
        for c in 0..3 {
            for row in 0..3 {
                o[c][row] = a[0][row] * r[c][0] + a[1][row] * r[c][1] + a[2][row] * r[c][2];
            }
        }
        M3(o)
    }
}

/// `Quaternionf.mul`.
fn qmul(a: [f32; 4], q: [f32; 4]) -> [f32; 4] {
    let [x, y, z, w] = a;
    let [qx, qy, qz, qw] = q;
    [
        w * qx + (x * qw + (y * qz + -z * qy)),
        w * qy + (-x * qz + (y * qw + z * qx)),
        w * qz + (x * qy + (-y * qx + z * qw)),
        w * qw + (-x * qx + (-y * qy + -z * qz)),
    ]
}

/// `GivensParameters`: the sine and cosine of half an angle.
#[derive(Clone, Copy)]
struct Givens {
    sin: f32,
    cos: f32,
}

impl Givens {
    fn unnormalized(sin: f32, cos: f32) -> Givens {
        let w = 1.0 / (sin * sin + cos * cos).sqrt();
        Givens { sin: w * sin, cos: w * cos }
    }
    fn inverse(self) -> Givens {
        Givens { sin: -self.sin, cos: self.cos }
    }
    fn c(self) -> f32 {
        self.cos * self.cos - self.sin * self.sin
    }
    fn s(self) -> f32 {
        2.0 * self.sin * self.cos
    }
    fn quat_x(self) -> [f32; 4] {
        [self.sin, 0.0, 0.0, self.cos]
    }
    fn quat_y(self) -> [f32; 4] {
        [0.0, self.sin, 0.0, self.cos]
    }
    fn quat_z(self) -> [f32; 4] {
        [0.0, 0.0, self.sin, self.cos]
    }
    fn mat_x(self) -> M3 {
        let (c, s) = (self.c(), self.s());
        M3([[1.0, 0.0, 0.0], [0.0, c, s], [0.0, -s, c]])
    }
    fn mat_y(self) -> M3 {
        let (c, s) = (self.c(), self.s());
        M3([[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]])
    }
    fn mat_z(self) -> M3 {
        let (c, s) = (self.c(), self.s());
        M3([[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]])
    }
}

/// `MatrixUtil.approxGivensQuat`.
fn approx_givens(a11: f32, a12: f32, a22: f32) -> Givens {
    // `G = 3 + 2 * sqrt(2)`; `PI_4 = GivensParameters.fromPositiveAngle(PI / 4)`.
    let g = 3.0 + 2.0 * 2.0f32.sqrt();
    let ch = 2.0 * (a11 - a22);
    if g * a12 * a12 < ch * ch {
        Givens::unnormalized(a12, ch)
    } else {
        let half = (std::f64::consts::PI / 4.0) as f32 / 2.0;
        let sin = (half as f64).sin() as f32;
        Givens { sin, cos: cos_from_sin(sin, half) }
    }
}

/// `MatrixUtil.qrGivensQuat`.
fn qr_givens(a1: f32, a2: f32) -> Givens {
    let p = (a1 as f64).hypot(a2 as f64) as f32;
    let mut sh = if p > 1.0e-6 { a2 } else { 0.0 };
    let mut ch = a1.abs() + if p > 1.0e-6 { p } else { 1.0e-6 };
    if a1 < 0.0 {
        std::mem::swap(&mut sh, &mut ch);
    }
    Givens::unnormalized(sh, ch)
}

/// `MatrixUtil.similarityTransform`: `a = q^T * a * q`.
fn similarity(a: &mut M3, q: &M3) {
    let aq = a.mul(q);
    *a = q.transpose().mul(&aq);
}

/// `MatrixUtil.stepJacobi`.
fn step_jacobi(m: &mut M3, out: &mut [f32; 4]) {
    if m.0[0][1] * m.0[0][1] + m.0[1][0] * m.0[1][0] > 1.0e-6 {
        let p = approx_givens(m.0[0][0], 0.5 * (m.0[0][1] + m.0[1][0]), m.0[1][1]);
        *out = qmul(*out, p.quat_z());
        similarity(m, &p.mat_z());
    }
    if m.0[0][2] * m.0[0][2] + m.0[2][0] * m.0[2][0] > 1.0e-6 {
        let p = approx_givens(m.0[0][0], 0.5 * (m.0[0][2] + m.0[2][0]), m.0[2][2]).inverse();
        *out = qmul(*out, p.quat_y());
        similarity(m, &p.mat_y());
    }
    if m.0[1][2] * m.0[1][2] + m.0[2][1] * m.0[2][1] > 1.0e-6 {
        let p = approx_givens(m.0[1][1], 0.5 * (m.0[1][2] + m.0[2][1]), m.0[2][2]);
        *out = qmul(*out, p.quat_x());
        similarity(m, &p.mat_x());
    }
}

/// `MatrixUtil.svdDecompose` of a 4x4 matrix `m[column][row]`.
pub fn decompose(m: &[[f32; 4]; 4]) -> Transformation {
    let factor = 1.0 / m[3][3];
    let mut input = M3([[0.0; 3]; 3]);
    for c in 0..3 {
        for r in 0..3 {
            input.0[c][r] = m[c][r] * factor;
        }
    }
    // The eigenvectors of input^T * input are the second rotation.
    let mut scratch = input.transpose().mul(&input);
    let mut v = [0.0, 0.0, 0.0, 1.0];
    for _ in 0..5 {
        step_jacobi(&mut scratch, &mut v);
    }
    v = normalize(v);
    let zero0 = (scratch.0[0][0] as f64) < 1.0e-6;
    let zero1 = (scratch.0[1][1] as f64) < 1.0e-6;
    let u012s = input.rotate(v);
    let mut u = [0.0, 0.0, 0.0, 1.0];
    let p = if zero0 { qr_givens(u012s.0[1][1], -u012s.0[1][0]) } else { qr_givens(u012s.0[0][0], u012s.0[0][1]) };
    u = qmul(u, p.quat_z());
    let u12s = p.mat_z().transpose().mul(&u012s);
    let p = if zero0 { qr_givens(u12s.0[2][2], -u12s.0[2][0]) } else { qr_givens(u12s.0[0][0], u12s.0[0][2]) }.inverse();
    u = qmul(u, p.quat_y());
    let u2s = p.mat_y().transpose().mul(&u12s);
    let p = if zero1 { qr_givens(u2s.0[2][2], -u2s.0[2][1]) } else { qr_givens(u2s.0[1][1], u2s.0[1][2]) };
    u = qmul(u, p.quat_x());
    let sm = p.mat_x().transpose().mul(&u2s);
    Transformation {
        translation: [m[3][0] * factor, m[3][1] * factor, m[3][2] * factor],
        left: u,
        scale: [sm.0[0][0], sm.0[1][1], sm.0[2][2]],
        right: [-v[0], -v[1], -v[2], v[3]],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floats_tag(v: &[f32]) -> Tag {
        Tag::List(5, v.iter().map(|&x| Tag::Float(x)).collect())
    }

    #[test]
    fn parts_change_as_if_all_were_written_and_read() {
        let floats = |v: &[f32]| Tag::List(5, v.iter().map(|x| Tag::Float(*x)).collect());
        let t = Transformation { translation: [1.0, -2.5, 3.0], left: [0.1, 0.7, -0.2, 0.66], scale: [2.0, 3.0, 4.0], right: [0.0, 0.3827, 0.0, 0.9239] };
        let some = [
            ("translation", floats(&[4.0, 5.0, 6.0])),
            ("left_rotation", floats(&[0.0, 0.5, 0.0, 0.5])),
            ("scale", floats(&[7.0, 7.0, 7.0])),
            ("scale", floats(&[7.0, 7.0])),
            ("scale", floats(&[7.0, 7.0, 7.0, 8.0])),
            ("right_rotation", floats(&[1.0, 0.0, 0.0, 1.0])),
            ("else", Tag::Int(3)),
        ];
        for n in 0..1 << some.len() {
            let mut parts = Compound::new();
            some.iter().enumerate().filter(|(i, _)| n >> i & 1 == 1).for_each(|(_, (k, v))| parts.insert(*k, v.clone()));
            let mut whole = write(&t);
            parts.0.iter().for_each(|(k, v)| whole.insert(k, v.clone()));
            assert_eq!(change(&t, &parts), read(&Tag::Compound(whole)), "{parts:?}");
        }
        let mut turn = Compound::new();
        turn.insert("left_rotation", Tag::Compound(Compound::new()));
        assert_eq!(change(&t, &turn), None);
    }

    #[test]
    fn the_four_parts_read_back_as_written() {
        let t = Transformation { translation: [0.5, 1.0, -2.0], left: [0.0, 0.0, 0.0, 1.0], scale: [2.0, 3.0, 4.0], right: [0.0, 0.0, 0.0, 1.0] };
        assert_eq!(read(&Tag::Compound(write(&t))), Some(t));
        // A part missing: not a transformation at all.
        let mut c = write(&t);
        c.remove("scale");
        assert_eq!(read(&Tag::Compound(c)), None);
    }

    #[test]
    fn quaternions_are_normalised_and_axis_angles_turned_into_them() {
        let mut c = write(&IDENTITY);
        c.insert("left_rotation", floats_tag(&[0.0, 0.0, 0.0, 2.0]));
        let mut aa = Compound::new();
        aa.insert("angle", Tag::Float(std::f32::consts::PI));
        aa.insert("axis", floats_tag(&[0.0, 1.0, 0.0]));
        c.insert("right_rotation", Tag::Compound(aa));
        let t = read(&Tag::Compound(c)).unwrap();
        assert_eq!(t.left, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(t.right[1], 1.0);
        assert!(t.right[3].abs() < 1.0e-6);
    }

    /// A rotation that comes to -0.0 is saved as 0.0 (`FloatTag.valueOf`), and is that once the
    /// entity is read again.
    #[test]
    fn a_saved_zero_has_no_sign() {
        let m = [1.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let bits = |t: &Transformation| t.right.map(f32::to_bits);
        let t = read(&floats_tag(&m)).unwrap();
        assert_eq!(bits(&t)[..3], [(-0.0f32).to_bits(); 3]);
        assert_eq!(bits(&read(&Tag::Compound(write(&t))).unwrap())[..3], [0; 3]);
        let mut out = Vec::new();
        crate::nbt::put_payload(&mut out, &Tag::Double(-0.0));
        assert_eq!(out, [0; 8]);
    }

    #[test]
    fn a_plain_matrix_comes_apart_into_its_scale_and_translation() {
        // Rows: scale 2, 3, 4 and a move by (5, 6, 7).
        let m = [2.0, 0.0, 0.0, 5.0, 0.0, 3.0, 0.0, 6.0, 0.0, 0.0, 4.0, 7.0, 0.0, 0.0, 0.0, 1.0];
        let t = read(&floats_tag(&m)).unwrap();
        assert_eq!(t.translation, [5.0, 6.0, 7.0]);
        assert_eq!(t.scale, [2.0, 3.0, 4.0]);
        assert_eq!(t.left, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(t.right, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(read(&floats_tag(&m[..15])), None);
    }
}
