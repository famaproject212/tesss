use serde::{Deserialize, Serialize};

/// Easing untuk SEGMEN yang dimulai di keyframe ini sampai keyframe berikutnya.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Easing {
    /// Nilai ditahan sampai keyframe berikutnya (step).
    Hold,
    #[default]
    Linear,
    Smoothstep,
    /// Cubic-bezier gaya CSS: P0=(0,0), P1=(x1,y1), P2=(x2,y2), P3=(1,1). y boleh keluar [0,1] (overshoot/bounce).
    Bezier { x1: f32, y1: f32, x2: f32, y2: f32 },
}

impl Easing {
    pub const EASE_IN_OUT: Easing = Easing::Bezier { x1: 0.42, y1: 0.0, x2: 0.58, y2: 1.0 };

    /// Memetakan progres waktu p∈[0,1] → progres nilai (bisa di luar [0,1] untuk overshoot).
    pub fn apply(&self, p: f32) -> f32 {
        match *self {
            Easing::Hold => if p >= 1.0 { 1.0 } else { 0.0 },
            Easing::Linear => p,
            Easing::Smoothstep => p * p * (3.0 - 2.0 * p),
            Easing::Bezier { x1, y1, x2, y2 } => cubic_bezier(x1, y1, x2, y2, p),
        }
    }
}

// Satu komponen bezier kubik dengan titik kontrol 0, a, b, 1.
fn bez(a: f32, b: f32, s: f32) -> f32 {
    let u = 1.0 - s;
    3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
}
fn dbez(a: f32, b: f32, s: f32) -> f32 {
    let u = 1.0 - s;
    3.0 * u * u * a + 6.0 * u * s * (b - a) + 3.0 * s * s * (1.0 - b)
}

/// Menyelesaikan x(s) = p untuk s (Newton-Raphson, fallback bisection), lalu mengembalikan y(s).
/// x1,x2 di-clamp ke [0,1] agar x(s) monoton ⇒ solusi unik.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, p: f32) -> f32 {
    if p <= 0.0 { return 0.0; }
    if p >= 1.0 { return 1.0; }
    let (x1, x2) = (x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0));
    let mut s = p;
    for _ in 0..8 {
        let err = bez(x1, x2, s) - p;
        if err.abs() < 1e-6 { return bez(y1, y2, s); }
        let d = dbez(x1, x2, s);
        if d.abs() < 1e-6 { break; }
        s -= err / d;
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    s = p;
    for _ in 0..32 {
        if bez(x1, x2, s) < p { lo = s } else { hi = s }
        s = 0.5 * (lo + hi);
    }
    bez(y1, y2, s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linear_bezier_is_identity() {
        for i in 0..=10 {
            let p = i as f32 / 10.0;
            assert!((cubic_bezier(0.0, 0.0, 1.0, 1.0, p) - p).abs() < 1e-4);
        }
    }
    #[test]
    fn smoothstep_equals_bezier_third_points() {
        // smoothstep ≡ bezier(1/3, 0, 2/3, 1)
        for i in 0..=10 {
            let p = i as f32 / 10.0;
            let a = Easing::Smoothstep.apply(p);
            let b = cubic_bezier(1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0, p);
            assert!((a - b).abs() < 1e-3);
        }
    }
}
