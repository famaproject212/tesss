//! Rasterisasi layer ke buffer & compositing (blend mode). CPU; antarmuka `paint` dibuat agar
//! mudah diganti compute shader (wgpu) tanpa mengubah pipeline di render.rs.
use crate::{
    frame::{par_rows, Frame},
    math::{Mat3, Rgba, Vec2},
    model::{BlendMode, ShapeKind},
};

/// Bounding box piksel (x0,y0,x1,y1) dari kotak lokal ±half setelah ditransformasi; None bila di luar layar.
pub fn pixel_bounds(m: &Mat3, half: Vec2, w: u32, h: u32) -> Option<(usize, usize, usize, usize)> {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for c in [[-half[0], -half[1]], [half[0], -half[1]], [half[0], half[1]], [-half[0], half[1]]] {
        let p = m.apply(c);
        x0 = x0.min(p[0]); y0 = y0.min(p[1]); x1 = x1.max(p[0]); y1 = y1.max(p[1]);
    }
    let (x0, y0) = ((x0.floor() - 1.0).max(0.0) as usize, (y0.floor() - 1.0).max(0.0) as usize);
    let (x1, y1) = ((x1.ceil() + 1.0).min(w as f32) as usize, (y1.ceil() + 1.0).min(h as f32) as usize);
    if x0 >= x1 || y0 >= y1 { None } else { Some((x0, y0, x1, y1)) }
}

/// Mengecat piksel di dalam bbox: `shade(p_lokal)` → warna premultiplied linear. Inverse mapping.
pub fn paint<F: Fn(Vec2) -> Rgba + Sync>(frame: &mut Frame, m: &Mat3, half: Vec2, shade: F) {
    let Some((x0, y0, x1, y1)) = pixel_bounds(m, half, frame.width, frame.height) else { return };
    let Some(inv) = m.inverse() else { return };
    let w = frame.width as usize;
    par_rows(&mut frame.data, w, |y, row| {
        if y < y0 || y >= y1 { return; }
        for x in x0..x1 {
            let c = shade(inv.apply([x as f32 + 0.5, y as f32 + 0.5]));
            if c[3] > 0.0 { row[x * 4..x * 4 + 4].copy_from_slice(&c); }
        }
    });
}

/// `fill` = premultiplied linear. Coverage AA 1-piksel dari SDF.
pub fn draw_shape(frame: &mut Frame, shape: &ShapeKind, m: &Mat3, fill: Rgba) {
    let s = m.scale_factor(); // jarak lokal → piksel
    paint(frame, m, shape.half_extents(), |p| {
        let cov = (0.5 - shape.sdf(p) * s).clamp(0.0, 1.0);
        [fill[0] * cov, fill[1] * cov, fill[2] * cov, fill[3] * cov]
    });
}

/// Tekstur berpusat di origin lokal. Catatan: tanpa mipmap ⇒ aliasing saat diperkecil banyak (roadmap).
pub fn draw_texture(frame: &mut Frame, tex: &Frame, m: &Mat3) {
    let (tw, th) = (tex.width as f32, tex.height as f32);
    paint(frame, m, [tw * 0.5, th * 0.5], |p| tex.sample(p[0] + tw * 0.5, p[1] + th * 0.5));
}

/// Mengalikan buffer dengan coverage mask (bentuk SDF + feather), dihitung di ruang lokal layer.
pub fn apply_mask(frame: &mut Frame, m: &Mat3, shape: &ShapeKind, offset: Vec2, feather: f32, invert: bool) {
    let Some(inv) = m.inverse() else { return };
    let w = frame.width as usize;
    let wd = feather.max(1.0 / m.scale_factor().max(1e-6)); // minimal selebar 1 piksel
    par_rows(&mut frame.data, w, |y, row| {
        for x in 0..w {
            let p = inv.apply([x as f32 + 0.5, y as f32 + 0.5]);
            let d = shape.sdf([p[0] - offset[0], p[1] - offset[1]]);
            let mut cov = (0.5 - d / wd).clamp(0.0, 1.0);
            if invert { cov = 1.0 - cov; }
            for v in &mut row[x * 4..x * 4 + 4] { *v *= cov; }
        }
    });
}

/// Blend separable pada warna un-premultiplied: cb = backdrop, cs = source.
fn blend_fn(mode: BlendMode, cb: f32, cs: f32) -> f32 {
    match mode {
        BlendMode::Normal => cs,
        BlendMode::Add => cb + cs, // HDR: tidak di-clamp
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => cb + cs - cb * cs,
        BlendMode::Overlay => if cb <= 0.5 { 2.0 * cb * cs } else { 1.0 - 2.0 * (1.0 - cb) * (1.0 - cs) },
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::Difference => (cb - cs).abs(),
    }
}

/// Komposit `src` di atas `dst` (W3C compositing, premultiplied):
///   Cr = (1−αs)·Cb' + (1−αb)·Cs' + αs·αb·B(cb, cs)        αr = αs + αb − αs·αb
pub fn blend_over(dst: &mut Frame, src: &Frame, mode: BlendMode, opacity: f32) {
    let w = dst.width as usize;
    let stride = w * 4;
    par_rows(&mut dst.data, w, |y, row| {
        let s = &src.data[y * stride..(y + 1) * stride];
        for (d, s) in row.chunks_exact_mut(4).zip(s.chunks_exact(4)) {
            let sa = s[3] * opacity;
            if sa <= 0.0 { continue; }
            let ba = d[3];
            for i in 0..3 {
                let sp = s[i] * opacity;
                let cs = s[i] / s[3];
                let cb = if ba > 0.0 { d[i] / ba } else { 0.0 };
                d[i] = (1.0 - sa) * d[i] + (1.0 - ba) * sp + sa * ba * blend_fn(mode, cb, cs);
            }
            d[3] = sa + ba - sa * ba;
        }
    });
}
