//! Frame buffer: RGBA f32, ruang LINEAR, alpha PREMULTIPLIED.
//! Trade-off: f32 memakan 16 B/piksel (1080p ≈ 33 MB/buffer) tetapi mendukung HDR (glow/exposure tanpa clipping)
//! dan compositing yang benar secara fisik. Jalur GPU nantinya memakai rgba16float.
use crate::math::Lerp;
use std::sync::OnceLock;
use std::thread;

#[derive(Clone, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<f32>,
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

static LUT: OnceLock<Vec<u8>> = OnceLock::new();
fn lut() -> &'static Vec<u8> {
    LUT.get_or_init(|| (0..=8192).map(|i| (linear_to_srgb(i as f32 / 8192.0) * 255.0 + 0.5) as u8).collect())
}

impl Frame {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, data: vec![0.0; (width * height * 4) as usize] }
    }
    pub fn filled(width: u32, height: u32, px: [f32; 4]) -> Self {
        let mut f = Self::new(width, height);
        for p in f.data.chunks_exact_mut(4) { p.copy_from_slice(&px); }
        f
    }

    /// Sampling bilinear; piksel di luar frame dianggap transparan (memberi tepi halus pada tekstur).
    pub fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let (fx, fy) = (x - 0.5, y - 0.5); // pusat piksel berada di +0.5
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as i32, y0 as i32);
        let px = |xx: i32, yy: i32| -> [f32; 4] {
            if xx < 0 || yy < 0 || xx >= self.width as i32 || yy >= self.height as i32 {
                return [0.0; 4];
            }
            let i = ((yy as u32 * self.width + xx as u32) * 4) as usize;
            [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
        };
        let top = <[f32; 4]>::lerp(px(x0, y0), px(x0 + 1, y0), tx);
        let bot = <[f32; 4]>::lerp(px(x0, y0 + 1), px(x0 + 1, y0 + 1), tx);
        <[f32; 4]>::lerp(top, bot, ty)
    }

    /// Membangun frame baru dengan memetakan tiap piksel tujuan → koordinat sumber (inverse mapping).
    pub fn remap<F: Fn(f32, f32) -> [f32; 2] + Sync>(&self, f: F) -> Frame {
        let mut out = Frame::new(self.width, self.height);
        let w = self.width as usize;
        par_rows(&mut out.data, w, |y, row| {
            for x in 0..w {
                let p = f(x as f32 + 0.5, y as f32 + 0.5);
                row[x * 4..x * 4 + 4].copy_from_slice(&self.sample(p[0], p[1]));
            }
        });
        out
    }

    pub fn transpose(&self) -> Frame {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut o = Frame::new(self.height, self.width);
        for y in 0..h {
            for x in 0..w {
                let (s, d) = ((y * w + x) * 4, (x * h + y) * 4);
                o.data[d..d + 4].copy_from_slice(&self.data[s..s + 4]);
            }
        }
        o
    }

    /// Linear premultiplied → sRGB 8-bit straight alpha (siap untuk canvas/encoder). Memakai LUT 8192 entri.
    pub fn to_rgba8(&self) -> Vec<u8> {
        let l = lut();
        let mut out = vec![0u8; self.data.len()];
        for (o, p) in out.chunks_exact_mut(4).zip(self.data.chunks_exact(4)) {
            let a = p[3];
            if a <= 0.0 { continue; }
            let inv = 1.0 / a;
            for i in 0..3 {
                o[i] = l[((p[i] * inv).clamp(0.0, 1.0) * 8192.0) as usize];
            }
            o[3] = (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
        out
    }
}

/// Menjalankan `f(y, row)` untuk tiap baris secara paralel (thread::scope, tanpa dependensi).
/// Baris saling lepas ⇒ aman tanpa lock. Ganti dengan rayon bila ingin work-stealing.
pub fn par_rows<F: Fn(usize, &mut [f32]) + Sync>(data: &mut [f32], width: usize, f: F) {
    let stride = width * 4;
    if stride == 0 || data.is_empty() { return; }
    let rows = data.len() / stride;
    let n = thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(rows).max(1);
    let per = (rows + n - 1) / n;
    thread::scope(|s| {
        for (ci, chunk) in data.chunks_mut(per * stride).enumerate() {
            let f = &f;
            s.spawn(move || {
                for (ri, row) in chunk.chunks_mut(stride).enumerate() {
                    f(ci * per + ri, row);
                }
            });
        }
    });
}
