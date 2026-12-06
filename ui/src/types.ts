// Kontrak data — cermin 1:1 dari Rust (serde camelCase). Ubah di kedua sisi bersamaan.
export type Vec2 = [number, number];
export type Rgba = [number, number, number, number];

export type Easing =
  | { type: 'hold' }
  | { type: 'linear' }
  | { type: 'smoothstep' }
  | { type: 'bezier'; x1: number; y1: number; x2: number; y2: number };

export interface Keyframe<T> { t: number; value: T; easing: Easing }
export interface Animated<T> { base: T; keys: Keyframe<T>[] }
type A = Animated<number>;

export type BlendMode = 'normal' | 'add' | 'multiply' | 'screen' | 'overlay' | 'darken' | 'lighten' | 'difference';
export type ShapeKind =
  | { type: 'rect'; width: number; height: number; radius: number }
  | { type: 'ellipse'; rx: number; ry: number };

export type LayerKind =
  | { type: 'shape'; shape: ShapeKind; fill: Animated<Rgba> }
  | { type: 'text'; content: string; font: string; fontSize: number; color: Rgba }
  | { type: 'media'; src: string; mediaKind: 'image' | 'video'; timeOffset: number; width: number; height: number }
  | { type: 'null' }
  | { type: 'group'; children: string[] };

export interface TransformProps {
  anchor: Animated<Vec2>; position: Animated<Vec2>; scale: Animated<Vec2>;
  rotation: A; skew: A; opacity: A;
}
export interface Mask { shape: ShapeKind; offset: Animated<Vec2>; feather: A; invert: boolean }

// ── Efek ──
export interface ShakeParams { amplitude: A; frequency: A; rotation: A; seed: number }
export interface WaveParams { amount: A; size: A; evolution: A; octaves: number; seed: number }
export interface ColorGradeParams { exposure: A; contrast: A; saturation: A }
export interface GlowParams { threshold: A; radius: A; intensity: A }
export interface TileMirrorParams { mode: 'tile' | 'mirrorX' | 'mirrorY' | 'mirrorXY'; cols: A; rows: A; mirrorEdges: boolean }
export interface RgbSplitParams { amount: A; angle: A }

export type EffectKind =
  | ({ type: 'shake' } & ShakeParams)
  | ({ type: 'wave' } & WaveParams)
  | ({ type: 'colorGrade' } & ColorGradeParams)
  | ({ type: 'glow' } & GlowParams)
  | ({ type: 'tileMirror' } & TileMirrorParams)
  | ({ type: 'rgbSplit' } & RgbSplitParams);
export type EffectType = EffectKind['type'];
export type Effect = { id: string; enabled: boolean } & EffectKind;

export interface Layer {
  id: string; name: string; kind: LayerKind; parent: string | null;
  inPoint: number; outPoint: number; visible: boolean; locked: boolean; solo: boolean;
  blend: BlendMode; transform: TransformProps; effects: Effect[]; mask: Mask | null;
}

export interface Project {
  version: number; name: string; width: number; height: number; fps: number;
  duration: number; background: Rgba;
  motionBlur: { enabled: boolean; samples: number; shutterAngle: number };
  layers: Layer[]; // indeks 0 = paling bawah
}

// ── Command (UI → Rust) ──
export type TransformProp = 'anchor' | 'position' | 'scale' | 'rotation' | 'skew' | 'opacity';
export type PropTarget =
  | { kind: 'transform'; prop: TransformProp }
  | { kind: 'effectParam'; effectId: string; param: string };
export type PropValue = number | Vec2;

export type Command =
  | { type: 'addLayer'; layer: Layer; index?: number }
  | { type: 'removeLayer'; id: string }
  | { type: 'reorderLayer'; id: string; newIndex: number }
  | { type: 'replaceLayer'; layer: Layer }
  | { type: 'setParent'; id: string; parent: string | null }
  | { type: 'setLayerFlags'; id: string; visible?: boolean; locked?: boolean; solo?: boolean }
  | { type: 'setTiming'; id: string; inPoint: number; outPoint: number }
  | { type: 'splitLayer'; id: string; at: number; newId: string }
  | { type: 'setBlend'; id: string; blend: BlendMode }
  | { type: 'setBase'; layerId: string; target: PropTarget; value: PropValue }
  | { type: 'setKeyframe'; layerId: string; target: PropTarget; t: number; value: PropValue; easing?: Easing }
  | { type: 'removeKeyframe'; layerId: string; target: PropTarget; t: number }
  | { type: 'moveKeyframe'; layerId: string; target: PropTarget; from: number; to: number }
  | { type: 'setKeyEasing'; layerId: string; target: PropTarget; t: number; easing: Easing }
  | { type: 'addEffect'; layerId: string; effect: Effect; index?: number }
  | { type: 'removeEffect'; layerId: string; effectId: string }
  | { type: 'reorderEffect'; layerId: string; effectId: string; newIndex: number }
  | { type: 'setEffectEnabled'; layerId: string; effectId: string; enabled: boolean };

export type Codec = { type: 'h264'; crf: number } | { type: 'proRes4444' };
export interface ExportSpec {
  width: number; height: number; fps: number; startFrame: number; endFrame: number; output: string; codec: Codec;
}
export type ExportStatus = { state: 'running' } | { state: 'done' } | { state: 'cancelled' } | { state: 'failed'; message: string };
export interface ExportProgress { written: number; total: number; status: ExportStatus }
