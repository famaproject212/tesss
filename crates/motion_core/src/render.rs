//! Pipeline render satu frame: evaluasi waktu → transform dunia → raster layer → efek → mask → blend.
use crate::{
    frame::{srgb_to_linear as lin, Frame},
    math::{Mat3, Rgba},
    model::{BlendMode, Layer, LayerKind, Project},
    effects::EffectCtx,
    raster::{apply_mask, blend_over, draw_shape, draw_texture},
};
use std::collections::HashSet;

/// Sumber frame media (decoder video/gambar). Kembalikan frame LINEAR premultiplied.
/// Implementasi nyata: ffmpeg/gstreamer dengan cache frame; di sini hanya kontrak.
pub trait MediaProvider: Send + Sync {
    fn frame(&self, src: &str, time_sec: f64) -> Option<Frame>;
}
/// Rasterizer teks (mis. cosmic-text/fontdue). `color` = linear straight; hasil = linear premultiplied.
pub trait TextRasterizer: Send + Sync {
    fn rasterize(&self, content: &str, font: &str, size_px: f32, color: Rgba) -> Option<Frame>;
}

pub struct Providers {
    pub media: Box<dyn MediaProvider>,
    pub text: Box<dyn TextRasterizer>,
}
struct NullProvider;
impl MediaProvider for NullProvider { fn frame(&self, _: &str, _: f64) -> Option<Frame> { None } }
impl TextRasterizer for NullProvider { fn rasterize(&self, _: &str, _: &str, _: f32, _: Rgba) -> Option<Frame> { None } }
impl Providers {
    pub fn null() -> Self { Providers { media: Box::new(NullProvider), text: Box::new(NullProvider) } }
}

#[derive(Clone, Copy)]
pub struct RenderOptions {
    /// 1.0 = resolusi proyek; preview memakai <1 (mis. 0.5) untuk kecepatan.
    pub scale: f32,
}

pub fn render_frame(project: &Project, time: f64, providers: &Providers, opts: RenderOptions) -> Frame {
    let mb = &project.motion_blur;
    if mb.enabled && mb.samples > 1 {
        return render_motion_blur(project, time, providers, opts);
    }
    render_single(project, time, providers, opts)
}

/// Motion blur = rata-rata beberapa sub-frame di dalam jendela shutter (evaluator keyframe bersifat sub-frame).
/// Trade-off: biaya ×N. Optimasi: preview hanya blur saat ada gerak, atau kurangi sampel saat scrubbing.
fn render_motion_blur(project: &Project, time: f64, providers: &Providers, opts: RenderOptions) -> Frame {
    let mb = &project.motion_blur;
    let n = mb.samples.clamp(2, 64) as usize;
    let shutter = (mb.shutter_angle / 360.0) as f64; // fraksi durasi frame
    let mut acc: Option<Frame> = None;
    for i in 0..n {
        let off = ((i as f64 + 0.5) / n as f64 - 0.5) * shutter;
        let f = render_single(project, time + off, providers, opts);
        match &mut acc {
            None => acc = Some(f),
            Some(a) => for (d, s) in a.data.iter_mut().zip(&f.data) { *d += *s },
        }
    }
    let mut out = acc.expect("n >= 2");
    let inv = 1.0 / n as f32;
    for v in out.data.iter_mut() { *v *= inv; }
    out
}

fn render_single(project: &Project, time: f64, providers: &Providers, opts: RenderOptions) -> Frame {
    let w = ((project.width as f32 * opts.scale).round() as u32).max(1);
    let h = ((project.height as f32 * opts.scale).round() as u32).max(1);
    let bg = project.background;
    let mut canvas = Frame::filled(w, h, [lin(bg[0]) * bg[3], lin(bg[1]) * bg[3], lin(bg[2]) * bg[3], bg[3]]);

    let mut grouped: HashSet<&str> = HashSet::new();
    for l in &project.layers {
        if let LayerKind::Group { children } = &l.kind {
            grouped.extend(children.iter().map(|c| c.as_str()));
        }
    }
    let cx = Ctx {
        project, time, providers, scale: opts.scale, w, h,
        any_solo: project.layers.iter().any(|l| l.solo),
    };
    for layer in &project.layers {
        if !grouped.contains(layer.id.as_str()) { cx.composite(layer, &mut canvas, 0); }
    }
    canvas
}

struct Ctx<'a> {
    project: &'a Project,
    time: f64,
    providers: &'a Providers,
    scale: f32,
    w: u32,
    h: u32,
    any_solo: bool,
}

impl Ctx<'_> {
    fn active(&self, l: &Layer, depth: u32) -> bool {
        l.visible
            && self.time >= l.in_point && self.time < l.out_point
            && (depth > 0 || !self.any_solo || l.solo) // solo hanya memfilter level teratas
    }

    fn composite(&self, layer: &Layer, dst: &mut Frame, depth: u32) {
        if depth > 8 || !self.active(layer, depth) { return; } // batas kedalaman: lindungi dari grup siklik
        if let Some((buf, opacity, blend)) = self.render_layer(layer, depth) {
            blend_over(dst, &buf, blend, opacity);
        }
    }

    fn render_layer(&self, layer: &Layer, depth: u32) -> Option<(Frame, f32, BlendMode)> {
        let t = self.time;
        let mut buf = Frame::new(self.w, self.h);
        // dunia = S(preview) · matriks dunia proyek
        let world = Mat3::scale(self.scale, self.scale).mul(&self.project.world_matrix(layer, t));
        match &layer.kind {
            LayerKind::Shape { shape, fill } => {
                let c = fill.eval(t);
                // interpolasi warna di sRGB (perilaku editor), compositing di linear
                draw_shape(&mut buf, shape, &world, [lin(c[0]) * c[3], lin(c[1]) * c[3], lin(c[2]) * c[3], c[3]]);
            }
            LayerKind::Text { content, font, font_size, color } => {
                let c = [lin(color[0]), lin(color[1]), lin(color[2]), color[3]];
                let tex = self.providers.text.rasterize(content, font, *font_size, c)?;
                draw_texture(&mut buf, &tex, &world);
            }
            LayerKind::Media { src, time_offset, .. } => {
                let ts = (t - layer.in_point) / self.project.fps as f64 + time_offset;
                let tex = self.providers.media.frame(src, ts)?;
                draw_texture(&mut buf, &tex, &world);
            }
            LayerKind::Null => return None,
            LayerKind::Group { children } => {
                for id in children {
                    if let Some(ch) = self.project.layer(id) { self.composite(ch, &mut buf, depth + 1); }
                }
            }
        }
        let ectx = EffectCtx { time: t, fps: self.project.fps, scale: self.scale };
        for e in layer.effects.iter().filter(|e| e.enabled) {
            e.kind.processor().apply(&mut buf, &ectx);
        }
        if let Some(m) = &layer.mask {
            apply_mask(&mut buf, &world, &m.shape, m.offset.eval(t), m.feather.eval(t), m.invert);
        }
        Some((buf, layer.transform.opacity.eval(t).clamp(0.0, 1.0), layer.blend))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{animated::Animated, model::ShapeKind};

    fn rect_project() -> Project {
        let mut p = Project::empty(100, 100, 30.0);
        p.layers.push(Layer::new(
            "a", "rect",
            LayerKind::Shape { shape: ShapeKind::Rect { width: 50.0, height: 50.0, radius: 0.0 }, fill: Animated::new([1.0, 0.0, 0.0, 1.0]) },
            [50.0, 50.0], 150.0,
        ));
        p
    }

    #[test]
    fn rect_center_is_red_and_corner_is_background() {
        let f = render_frame(&rect_project(), 0.0, &Providers::null(), RenderOptions { scale: 1.0 });
        let c = ((50 * 100 + 50) * 4) as usize;
        assert!((f.data[c] - 1.0).abs() < 1e-4 && f.data[c + 1].abs() < 1e-4);
        assert!(f.data[0].abs() < 1e-4); // sudut = latar hitam
    }

    #[test]
    fn effects_run_without_panic() {
        use crate::effects::*;
        let mut p = rect_project();
        let a = |v| Animated::new(v);
        p.layers[0].effects = vec![
            Effect { id: "s".into(), enabled: true, kind: EffectKind::Shake(Shake { amplitude: a(10.0), frequency: a(8.0), rotation: a(5.0), seed: 1 }) },
            Effect { id: "w".into(), enabled: true, kind: EffectKind::Wave(Wave { amount: a(6.0), size: a(20.0), evolution: a(0.5), octaves: 2, seed: 2 }) },
            Effect { id: "g".into(), enabled: true, kind: EffectKind::Glow(Glow { threshold: a(0.5), radius: a(10.0), intensity: a(1.0) }) },
            Effect { id: "c".into(), enabled: true, kind: EffectKind::ColorGrade(ColorGrade { exposure: a(0.5), contrast: a(1.2), saturation: a(1.1) }) },
            Effect { id: "t".into(), enabled: true, kind: EffectKind::TileMirror(TileMirror { mode: TileMode::Tile, cols: a(2.0), rows: a(2.0), mirror_edges: true }) },
            Effect { id: "r".into(), enabled: true, kind: EffectKind::RgbSplit(RgbSplit { amount: a(3.0), angle: a(0.0) }) },
        ];
        let f = render_frame(&p, 10.0, &Providers::null(), RenderOptions { scale: 1.0 });
        assert!(f.data.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn project_json_roundtrip() {
        let p = rect_project();
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(p, serde_json::from_str::<Project>(&json).unwrap());
    }
}
