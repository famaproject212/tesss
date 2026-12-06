//! Skema data proyek. Serialisasi JSON camelCase — cermin 1:1 dengan `ui/src/types.ts`.
use crate::{
    animated::Animated,
    effects::Effect,
    math::{Mat3, Rgba, Vec2},
};
use serde::{Deserialize, Serialize};

fn yes() -> bool { true }
fn one() -> u32 { 1 }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MotionBlur {
    pub enabled: bool,
    pub samples: u32,
    /// Derajat shutter (180° ⇒ buka setengah durasi frame).
    pub shutter_angle: f32,
}
impl Default for MotionBlur {
    fn default() -> Self { Self { enabled: false, samples: 8, shutter_angle: 180.0 } }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    #[serde(default = "one")]
    pub version: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    /// Durasi proyek dalam frame.
    pub duration: f64,
    /// Warna latar sRGB (straight alpha).
    pub background: Rgba,
    #[serde(default)]
    pub motion_blur: MotionBlur,
    /// Urutan painter: indeks 0 = paling bawah, terakhir = paling atas.
    pub layers: Vec<Layer>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TransformProps {
    /// Titik pivot dalam ruang lokal layer (origin = pusat layer).
    pub anchor: Animated<Vec2>,
    /// Posisi pivot di ruang parent (px proyek).
    pub position: Animated<Vec2>,
    /// 1.0 = 100%.
    pub scale: Animated<Vec2>,
    pub rotation: Animated<f32>,
    pub skew: Animated<f32>,
    pub opacity: Animated<f32>,
}

impl TransformProps {
    pub fn centered(c: Vec2) -> Self {
        Self {
            anchor: Animated::new([0.0, 0.0]),
            position: Animated::new(c),
            scale: Animated::new([1.0, 1.0]),
            rotation: Animated::new(0.0),
            skew: Animated::new(0.0),
            opacity: Animated::new(1.0),
        }
    }
    /// M = T(position) · R · Skew · S · T(−anchor)   (matriks LOKAL terhadap parent)
    pub fn matrix(&self, t: f64) -> Mat3 {
        let (a, p) = (self.anchor.eval(t), self.position.eval(t));
        let s = self.scale.eval(t);
        Mat3::translate(p[0], p[1])
            .mul(&Mat3::rotate(self.rotation.eval(t)))
            .mul(&Mat3::skew(self.skew.eval(t)))
            .mul(&Mat3::scale(s[0], s[1]))
            .mul(&Mat3::translate(-a[0], -a[1]))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ShapeKind {
    Rect { width: f32, height: f32, radius: f32 },
    Ellipse { rx: f32, ry: f32 },
}
impl ShapeKind {
    pub fn half_extents(&self) -> Vec2 {
        match *self {
            ShapeKind::Rect { width, height, .. } => [width * 0.5, height * 0.5],
            ShapeKind::Ellipse { rx, ry } => [rx, ry],
        }
    }
    /// Signed distance (satuan lokal; negatif = di dalam). Dipakai untuk anti-aliasing & mask.
    pub fn sdf(&self, p: Vec2) -> f32 {
        match *self {
            ShapeKind::Rect { width, height, radius } => {
                let r = radius.min(width.min(height) * 0.5).max(0.0);
                let q = [p[0].abs() - (width * 0.5 - r), p[1].abs() - (height * 0.5 - r)];
                let o = [q[0].max(0.0), q[1].max(0.0)];
                (o[0] * o[0] + o[1] * o[1]).sqrt() + q[0].max(q[1]).min(0.0) - r
            }
            // Aproksimasi SDF elips: (|p/r| − 1)·min(r) — cukup akurat untuk AA & feather.
            ShapeKind::Ellipse { rx, ry } => {
                let k = ((p[0] / rx).powi(2) + (p[1] / ry).powi(2)).sqrt();
                (k - 1.0) * rx.min(ry)
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind { Image, Video }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum LayerKind {
    Shape { shape: ShapeKind, fill: Animated<Rgba> },
    Text { content: String, font: String, font_size: f32, color: Rgba },
    Media { src: String, media_kind: MediaKind, time_offset: f64, width: u32, height: u32 },
    /// Null object: hanya membawa transform untuk parenting.
    Null,
    /// Group: dirender ke buffer sendiri (efek/blend berlaku pada hasil gabungan). Child tetap mewarisi
    /// transform group lewat `parent`; transform group TIDAK diterapkan dua kali pada buffer.
    Group { children: Vec<String> },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum BlendMode { #[default] Normal, Add, Multiply, Screen, Overlay, Darken, Lighten, Difference }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mask {
    pub shape: ShapeKind,
    pub offset: Animated<Vec2>,
    /// Lebar feather dalam satuan lokal layer.
    pub feather: Animated<f32>,
    pub invert: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub kind: LayerKind,
    pub parent: Option<String>,
    pub in_point: f64,
    pub out_point: f64,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub blend: BlendMode,
    pub transform: TransformProps,
    #[serde(default)]
    pub effects: Vec<Effect>,
    #[serde(default)]
    pub mask: Option<Mask>,
}

impl Layer {
    pub fn new(id: &str, name: &str, kind: LayerKind, center: Vec2, out_point: f64) -> Self {
        Layer {
            id: id.into(), name: name.into(), kind, parent: None,
            in_point: 0.0, out_point, visible: true, locked: false, solo: false,
            blend: BlendMode::Normal, transform: TransformProps::centered(center),
            effects: vec![], mask: None,
        }
    }
}

impl Project {
    pub fn empty(width: u32, height: u32, fps: f32) -> Self {
        Project {
            version: 1, name: "Untitled".into(), width, height, fps, duration: fps as f64 * 5.0,
            background: [0.0, 0.0, 0.0, 1.0], motion_blur: MotionBlur::default(), layers: vec![],
        }
    }
    pub fn layer(&self, id: &str) -> Option<&Layer> { self.layers.iter().find(|l| l.id == id) }
    pub fn layer_mut(&mut self, id: &str) -> Result<&mut Layer, String> {
        self.layers.iter_mut().find(|l| l.id == id).ok_or_else(|| format!("layer '{id}' not found"))
    }
    pub fn index_of(&self, id: &str) -> Result<usize, String> {
        self.layers.iter().position(|l| l.id == id).ok_or_else(|| format!("layer '{id}' not found"))
    }
    /// Apakah `anc` adalah `of` itu sendiri atau leluhurnya? (deteksi siklus parenting)
    pub fn is_ancestor_or_self(&self, anc: &str, of: &str) -> bool {
        let mut cur = Some(of);
        for _ in 0..=self.layers.len() {
            match cur {
                Some(c) if c == anc => return true,
                Some(c) => cur = self.layer(c).and_then(|l| l.parent.as_deref()),
                None => return false,
            }
        }
        true // rantai lebih panjang dari jumlah layer ⇒ sudah siklik
    }
    /// Matriks dunia = M_root · … · M_parent · M_layer. Rantai dibatasi agar data korup tidak hang.
    pub fn world_matrix(&self, layer: &Layer, t: f64) -> Mat3 {
        let mut m = layer.transform.matrix(t);
        let mut cur = layer;
        for _ in 0..self.layers.len() {
            let Some(p) = cur.parent.as_deref().and_then(|id| self.layer(id)) else { break };
            m = p.transform.matrix(t).mul(&m);
            cur = p;
        }
        m
    }
}
