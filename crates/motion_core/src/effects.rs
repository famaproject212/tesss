//! Effect chain modular. Menambah efek baru = (1) struct parameter, (2) `impl EffectProcessor`,
//! (3) satu varian di `EffectKind` + dua baris di `processor()/processor_mut()`.
//! Semua parameter berupa `Animated<f32>` ⇒ otomatis keyframe-able dan bisa di-target lewat `PropTarget::EffectParam`.
use crate::{
    animated::Animated,
    frame::{par_rows, Frame},
    math::{noise3, value_noise2, Mat3},
};
use serde::{Deserialize, Serialize};

fn yes() -> bool { true }

/// Konteks evaluasi efek. `scale` = skala resolusi preview/export terhadap proyek,
/// sehingga parameter berdimensi piksel (amplitudo, radius) terlihat sama di semua resolusi.
pub struct EffectCtx {
    pub time: f64,
    pub fps: f32,
    pub scale: f32,
}

pub trait EffectProcessor {
    /// Memodifikasi buffer layer (linear, premultiplied) di tempat.
    fn apply(&self, frame: &mut Frame, ctx: &EffectCtx);
    /// Akses parameter animatable lewat nama (dipakai command keyframe dari UI).
    fn param_mut(&mut self, name: &str) -> Option<&mut Animated<f32>>;
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Effect {
    pub id: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(flatten)]
    pub kind: EffectKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EffectKind {
    Shake(Shake),
    Wave(Wave),
    ColorGrade(ColorGrade),
    Glow(Glow),
    TileMirror(TileMirror),
    RgbSplit(RgbSplit),
}

impl EffectKind {
    pub fn processor(&self) -> &dyn EffectProcessor {
        match self {
            Self::Shake(e) => e, Self::Wave(e) => e, Self::ColorGrade(e) => e,
            Self::Glow(e) => e, Self::TileMirror(e) => e, Self::RgbSplit(e) => e,
        }
    }
    pub fn processor_mut(&mut self) -> &mut dyn EffectProcessor {
        match self {
            Self::Shake(e) => e, Self::Wave(e) => e, Self::ColorGrade(e) => e,
            Self::Glow(e) => e, Self::TileMirror(e) => e, Self::RgbSplit(e) => e,
        }
    }
}

// ───────────────────────── Shake / Oscillation ─────────────────────────
/// Goyang acak mulus: offset XY + rotasi dari value-noise 1D pada waktu·frekuensi.
/// Trade-off: frekuensi yang dianimasikan membuat noise "meloncat"; solusi lanjut = integrasikan fase.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Shake {
    pub amplitude: Animated<f32>, // px
    pub frequency: Animated<f32>, // Hz
    pub rotation: Animated<f32>,  // derajat maksimum
    pub seed: u32,
}
impl EffectProcessor for Shake {
    fn apply(&self, frame: &mut Frame, ctx: &EffectCtx) {
        let t = ctx.time;
        let x = (t / ctx.fps as f64) as f32 * self.frequency.eval(t);
        let amp = self.amplitude.eval(t) * ctx.scale;
        let dx = amp * value_noise2(x, 0.0, self.seed);
        let dy = amp * value_noise2(x, 0.0, self.seed.wrapping_add(1));
        let rot = self.rotation.eval(t) * value_noise2(x, 0.0, self.seed.wrapping_add(2));
        let c = [frame.width as f32 * 0.5, frame.height as f32 * 0.5];
        // M = T(c + d) · R · T(−c): putar di pusat canvas lalu geser; resample dengan invers.
        let m = Mat3::translate(c[0] + dx, c[1] + dy).mul(&Mat3::rotate(rot)).mul(&Mat3::translate(-c[0], -c[1]));
        let Some(inv) = m.inverse() else { return };
        *frame = frame.remap(|px, py| inv.apply([px, py]));
    }
    fn param_mut(&mut self, n: &str) -> Option<&mut Animated<f32>> {
        match n { "amplitude" => Some(&mut self.amplitude), "frequency" => Some(&mut self.frequency),
                  "rotation" => Some(&mut self.rotation), _ => None }
    }
}

// ───────────────────────── Turbulent Displace / Wave Warp ─────────────────────────
/// Displacement UV memakai fBm noise 3D (z = `evolution`, bisa di-keyframe untuk gerak bergelombang).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Wave {
    pub amount: Animated<f32>,    // px
    pub size: Animated<f32>,      // px per fitur noise
    pub evolution: Animated<f32>, // sumbu z noise
    pub octaves: u32,
    pub seed: u32,
}
impl EffectProcessor for Wave {
    fn apply(&self, frame: &mut Frame, ctx: &EffectCtx) {
        let t = ctx.time;
        let amt = self.amount.eval(t) * ctx.scale;
        if amt.abs() < 1e-3 { return; }
        let size = (self.size.eval(t) * ctx.scale).max(1.0);
        let z = self.evolution.eval(t);
        let oct = self.octaves.clamp(1, 6);
        *frame = frame.remap(|x, y| {
            let (u, v) = (x / size, y / size);
            let (mut dx, mut dy, mut a, mut f) = (0.0, 0.0, 1.0f32, 1.0f32);
            for o in 0..oct {
                let s = self.seed.wrapping_add(o * 7);
                dx += a * noise3(u * f, v * f, z * f, s);
                dy += a * noise3(u * f + 31.7, v * f - 17.3, z * f, s.wrapping_add(101));
                a *= 0.5; // tiap oktaf: amplitudo ½, frekuensi ×2
                f *= 2.0;
            }
            [x + dx * amt, y + dy * amt]
        });
    }
    fn param_mut(&mut self, n: &str) -> Option<&mut Animated<f32>> {
        match n { "amount" => Some(&mut self.amount), "size" => Some(&mut self.size),
                  "evolution" => Some(&mut self.evolution), _ => None }
    }
}

// ───────────────────────── Color / Exposure ─────────────────────────
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ColorGrade {
    pub exposure: Animated<f32>,   // EV (stop)
    pub contrast: Animated<f32>,   // 1 = netral
    pub saturation: Animated<f32>, // 1 = netral
}
impl EffectProcessor for ColorGrade {
    fn apply(&self, frame: &mut Frame, ctx: &EffectCtx) {
        let t = ctx.time;
        let gain = 2f32.powf(self.exposure.eval(t)); // +1 EV = ×2 cahaya (di ruang linear)
        let k = self.contrast.eval(t);
        let sat = self.saturation.eval(t);
        let w = frame.width as usize;
        par_rows(&mut frame.data, w, |_, row| {
            for px in row.chunks_exact_mut(4) {
                let a = px[3];
                if a <= 1e-6 { continue; }
                let mut c = [px[0] / a, px[1] / a, px[2] / a]; // un-premultiply
                for v in c.iter_mut() {
                    *v *= gain;
                    // kontras = kurva pangkat di sekitar abu-abu 18% (pivot linear)
                    *v = if *v > 0.0 { 0.18 * (*v / 0.18).powf(k) } else { 0.0 };
                }
                let l = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]; // luma Rec.709
                for i in 0..3 { px[i] = (l + (c[i] - l) * sat) * a; }
            }
        });
    }
    fn param_mut(&mut self, n: &str) -> Option<&mut Animated<f32>> {
        match n { "exposure" => Some(&mut self.exposure), "contrast" => Some(&mut self.contrast),
                  "saturation" => Some(&mut self.saturation), _ => None }
    }
}

// ───────────────────────── Glow ─────────────────────────
/// Ambil bagian terang di atas `threshold`, blur (3× box blur ≈ gaussian), tambahkan kembali (additive, HDR).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Glow {
    pub threshold: Animated<f32>, // ruang linear
    pub radius: Animated<f32>,    // px
    pub intensity: Animated<f32>,
}

fn box_h(f: &Frame, r: usize) -> Frame {
    let (w, stride) = (f.width as usize, f.width as usize * 4);
    let mut out = Frame::new(f.width, f.height);
    let win = (2 * r + 1) as f32;
    par_rows(&mut out.data, w, |y, row| {
        let s = &f.data[y * stride..(y + 1) * stride];
        for c in 0..4 {
            // running sum: O(1) per piksel, tak bergantung pada radius
            let mut sum: f32 = (0..=r.min(w - 1)).map(|x| s[x * 4 + c]).sum();
            for x in 0..w {
                row[x * 4 + c] = sum / win;
                if x + r + 1 < w { sum += s[(x + r + 1) * 4 + c]; }
                if x >= r { sum -= s[(x - r) * 4 + c]; }
            }
        }
    });
    out
}
fn blur(f: &Frame, r: usize) -> Frame {
    let mut a = f.clone();
    for _ in 0..3 { a = box_h(&a, r); }
    let mut t = a.transpose(); // blur vertikal = blur horizontal pada transpos (cache-friendly)
    for _ in 0..3 { t = box_h(&t, r); }
    t.transpose()
}

impl EffectProcessor for Glow {
    fn apply(&self, frame: &mut Frame, ctx: &EffectCtx) {
        let t = ctx.time;
        let (thr, inten) = (self.threshold.eval(t), self.intensity.eval(t));
        let r = ((self.radius.eval(t) * ctx.scale) * 0.5).round().max(1.0) as usize;
        if inten <= 0.0 { return; }
        let w = frame.width as usize;
        let mut bright = frame.clone();
        par_rows(&mut bright.data, w, |_, row| {
            for px in row.chunks_exact_mut(4) {
                let a = px[3];
                let m = if a > 1e-6 { px[0].max(px[1]).max(px[2]) / a } else { 0.0 };
                let k = (m - thr).max(0.0) / m.max(1e-4); // porsi kecerahan di atas threshold
                for v in px.iter_mut() { *v *= k; }
            }
        });
        let glow = blur(&bright, r);
        let stride = w * 4;
        par_rows(&mut frame.data, w, |y, row| {
            let g = &glow.data[y * stride..(y + 1) * stride];
            for (p, q) in row.chunks_exact_mut(4).zip(g.chunks_exact(4)) {
                for i in 0..3 { p[i] += q[i] * inten; }
                p[3] = (p[3] + q[3] * inten).min(1.0);
            }
        });
    }
    fn param_mut(&mut self, n: &str) -> Option<&mut Animated<f32>> {
        match n { "threshold" => Some(&mut self.threshold), "radius" => Some(&mut self.radius),
                  "intensity" => Some(&mut self.intensity), _ => None }
    }
}

// ───────────────────────── Tile / Mirror ─────────────────────────
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum TileMode { Tile, MirrorX, MirrorY, MirrorXY }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TileMirror {
    pub mode: TileMode,
    pub cols: Animated<f32>,
    pub rows: Animated<f32>,
    /// Pada mode Tile: balik tile berselang-seling agar sambungan mulus.
    pub mirror_edges: bool,
}
impl EffectProcessor for TileMirror {
    fn apply(&self, frame: &mut Frame, ctx: &EffectCtx) {
        let (w, h) = (frame.width as f32, frame.height as f32);
        let (cols, rows) = (self.cols.eval(ctx.time).max(1.0), self.rows.eval(ctx.time).max(1.0));
        let (mode, me) = (self.mode, self.mirror_edges);
        // koordinat dalam-tile: frac(u·n), dibalik pada tile ganjil bila mirror_edges
        let fold = |u: f32, n: f32| {
            let s = u * n;
            let i = s.floor();
            let f = s - i;
            if me && i.rem_euclid(2.0) == 1.0 { 1.0 - f } else { f }
        };
        *frame = frame.remap(|x, y| {
            let (mut u, mut v) = (x / w, y / h);
            match mode {
                TileMode::Tile => { u = fold(u, cols); v = fold(v, rows); }
                TileMode::MirrorX => if u > 0.5 { u = 1.0 - u },
                TileMode::MirrorY => if v > 0.5 { v = 1.0 - v },
                TileMode::MirrorXY => {
                    if u > 0.5 { u = 1.0 - u }
                    if v > 0.5 { v = 1.0 - v }
                }
            }
            [u * w, v * h]
        });
    }
    fn param_mut(&mut self, n: &str) -> Option<&mut Animated<f32>> {
        match n { "cols" => Some(&mut self.cols), "rows" => Some(&mut self.rows), _ => None }
    }
}

// ───────────────────────── RGB Split / Chromatic Aberration ─────────────────────────
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RgbSplit {
    pub amount: Animated<f32>, // px
    pub angle: Animated<f32>,  // derajat
}
impl EffectProcessor for RgbSplit {
    fn apply(&self, frame: &mut Frame, ctx: &EffectCtx) {
        let t = ctx.time;
        let amt = self.amount.eval(t) * ctx.scale;
        let (s, c) = self.angle.eval(t).to_radians().sin_cos();
        let (dx, dy) = (c * amt, s * amt);
        let src = frame.clone();
        let w = frame.width as usize;
        par_rows(&mut frame.data, w, |y, row| {
            for x in 0..w {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                // kanal R digeser −d, B digeser +d, G tetap
                let (r, g, b) = (src.sample(fx - dx, fy - dy), src.sample(fx, fy), src.sample(fx + dx, fy + dy));
                row[x * 4] = r[0];
                row[x * 4 + 1] = g[1];
                row[x * 4 + 2] = b[2];
                row[x * 4 + 3] = r[3].max(g[3]).max(b[3]);
            }
        });
    }
    fn param_mut(&mut self, n: &str) -> Option<&mut Animated<f32>> {
        match n { "amount" => Some(&mut self.amount), "angle" => Some(&mut self.angle), _ => None }
    }
}
