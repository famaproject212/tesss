//! Matematika dasar: interpolasi, matriks affine 2D, noise deterministik.
pub type Vec2 = [f32; 2];
pub type Rgba = [f32; 4];

/// Tipe yang bisa di-interpolasi linear (dipakai `Animated<T>`).
pub trait Lerp: Copy {
    fn lerp(a: Self, b: Self, t: f32) -> Self;
}
impl Lerp for f32 {
    fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }
}
impl<const N: usize> Lerp for [f32; N] {
    fn lerp(a: Self, b: Self, t: f32) -> Self {
        let mut o = a;
        for i in 0..N { o[i] = a[i] + (b[i] - a[i]) * t; }
        o
    }
}

/// Hermite smoothstep: 3t² − 2t³ (turunan 0 di kedua ujung).
pub fn smooth(t: f32) -> f32 { t * t * (3.0 - 2.0 * t) }

/// Matriks affine 2D [a b c d tx ty]:  x' = a·x + c·y + tx ;  y' = b·x + d·y + ty
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat3(pub [f32; 6]);

impl Mat3 {
    pub const IDENTITY: Mat3 = Mat3([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    pub fn translate(x: f32, y: f32) -> Self { Mat3([1.0, 0.0, 0.0, 1.0, x, y]) }
    pub fn scale(sx: f32, sy: f32) -> Self { Mat3([sx, 0.0, 0.0, sy, 0.0, 0.0]) }
    pub fn rotate(deg: f32) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        Mat3([c, s, -s, c, 0.0, 0.0])
    }
    /// Skew horizontal: x' = x + tan(k)·y
    pub fn skew(deg: f32) -> Self { Mat3([1.0, 0.0, deg.to_radians().tan(), 1.0, 0.0, 0.0]) }

    /// `self ∘ o` — terapkan `o` dulu, lalu `self` (urutan seperti perkalian matriks).
    pub fn mul(&self, o: &Mat3) -> Mat3 {
        let [a, b, c, d, tx, ty] = self.0;
        let [oa, ob, oc, od, otx, oty] = o.0;
        Mat3([
            a * oa + c * ob,
            b * oa + d * ob,
            a * oc + c * od,
            b * oc + d * od,
            a * otx + c * oty + tx,
            b * otx + d * oty + ty,
        ])
    }
    pub fn apply(&self, p: Vec2) -> Vec2 {
        let [a, b, c, d, tx, ty] = self.0;
        [a * p[0] + c * p[1] + tx, b * p[0] + d * p[1] + ty]
    }
    pub fn det(&self) -> f32 { self.0[0] * self.0[3] - self.0[1] * self.0[2] }
    /// Faktor skala rata-rata (dipakai untuk mengubah jarak SDF lokal → piksel).
    pub fn scale_factor(&self) -> f32 { self.det().abs().sqrt() }
    /// Invers via invers 2x2 (1/det · [[d,−c],[−b,a]]) dan translasi −L⁻¹·t.
    pub fn inverse(&self) -> Option<Mat3> {
        let det = self.det();
        if det.abs() < 1e-12 { return None; }
        let [a, b, c, d, tx, ty] = self.0;
        let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
        Some(Mat3([ia, ib, ic, id, -(ia * tx + ic * ty), -(ib * tx + id * ty)]))
    }
}

/// Hash integer → [-1, 1]. Deterministik: render ulang menghasilkan frame identik (penting untuk export).
pub fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x27d4_eb2d)
        ^ (y as u32).wrapping_mul(0x1656_67b1)
        ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15; h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13; h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    (h as f32 / u32::MAX as f32) * 2.0 - 1.0
}

/// Value noise 2D dengan interpolasi smoothstep. `y = 0` ⇒ noise 1D mulus (dipakai Shake).
pub fn value_noise2(x: f32, y: f32, seed: u32) -> f32 {
    let (xf, yf) = (x.floor(), y.floor());
    let (u, v) = (smooth(x - xf), smooth(y - yf));
    let (xi, yi) = (xf as i32, yf as i32);
    let (a, b) = (hash2(xi, yi, seed), hash2(xi + 1, yi, seed));
    let (c, d) = (hash2(xi, yi + 1, seed), hash2(xi + 1, yi + 1, seed));
    <f32 as Lerp>::lerp(<f32 as Lerp>::lerp(a, b, u), <f32 as Lerp>::lerp(c, d, u), v)
}

/// Noise 3D = blend dua irisan 2D (z = "evolution" yang bisa di-keyframe).
pub fn noise3(x: f32, y: f32, z: f32, seed: u32) -> f32 {
    let zi = z.floor();
    let k = zi as i32 as u32;
    <f32 as Lerp>::lerp(
        value_noise2(x, y, seed.wrapping_add(k)),
        value_noise2(x, y, seed.wrapping_add(k.wrapping_add(1))),
        smooth(z - zi),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matrix_inverse_roundtrip() {
        let m = Mat3::translate(30.0, -4.0).mul(&Mat3::rotate(33.0)).mul(&Mat3::scale(2.0, 0.5));
        let p = [7.0, 11.0];
        let q = m.inverse().unwrap().apply(m.apply(p));
        assert!((q[0] - p[0]).abs() < 1e-4 && (q[1] - p[1]).abs() < 1e-4);
    }
}
