// Cermin evaluator Rust di sisi UI — hanya untuk gizmo & hit-test (render tetap di Rust).
import { applyEasing } from './easing';
import type { Animated, Layer, Project, Vec2 } from './types';

type V = number | number[];
const lerp = (a: V, b: V, p: number): V =>
  typeof a === 'number' ? a + ((b as number) - a) * p : a.map((v, i) => v + ((b as number[])[i] - v) * p);

export function evalAnimated<T extends V>(a: Animated<T>, t: number): T {
  const k = a.keys;
  if (k.length === 0) return a.base;
  if (t <= k[0].t) return k[0].value;
  if (t >= k[k.length - 1].t) return k[k.length - 1].value;
  let lo = 0, hi = k.length - 1;                     // cari segmen dengan binary search
  while (hi - lo > 1) { const mid = (lo + hi) >> 1; if (k[mid].t <= t) lo = mid; else hi = mid; }
  const p = (t - k[lo].t) / (k[hi].t - k[lo].t);
  return lerp(k[lo].value, k[hi].value, applyEasing(k[lo].easing, p)) as T;
}

/** Affine [a b c d tx ty]: x' = a·x + c·y + tx ; y' = b·x + d·y + ty (sama dengan Rust Mat3). */
export type Mat = [number, number, number, number, number, number];
export const IDENT: Mat = [1, 0, 0, 1, 0, 0];
export const translate = (x: number, y: number): Mat => [1, 0, 0, 1, x, y];
export const scaleM = (x: number, y: number): Mat => [x, 0, 0, y, 0, 0];
export const rotateM = (deg: number): Mat => { const r = deg * Math.PI / 180, c = Math.cos(r), s = Math.sin(r); return [c, s, -s, c, 0, 0]; };
export const skewM = (deg: number): Mat => [1, 0, Math.tan(deg * Math.PI / 180), 1, 0, 0];

export function mul(m: Mat, o: Mat): Mat {          // m ∘ o
  const [a, b, c, d, tx, ty] = m, [oa, ob, oc, od, otx, oty] = o;
  return [a * oa + c * ob, b * oa + d * ob, a * oc + c * od, b * oc + d * od, a * otx + c * oty + tx, b * otx + d * oty + ty];
}
export const apply = (m: Mat, p: Vec2): Vec2 => [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]];
export const applyLinear = (m: Mat, p: Vec2): Vec2 => [m[0] * p[0] + m[2] * p[1], m[1] * p[0] + m[3] * p[1]];
export function invert(m: Mat): Mat | null {
  const det = m[0] * m[3] - m[1] * m[2];
  if (Math.abs(det) < 1e-12) return null;
  const ia = m[3] / det, ib = -m[1] / det, ic = -m[2] / det, id = m[0] / det;
  return [ia, ib, ic, id, -(ia * m[4] + ic * m[5]), -(ib * m[4] + id * m[5])];
}

export function localMatrix(l: Layer, t: number): Mat {
  const tr = l.transform, a = evalAnimated(tr.anchor, t), p = evalAnimated(tr.position, t), s = evalAnimated(tr.scale, t);
  return mul(mul(mul(mul(translate(p[0], p[1]), rotateM(evalAnimated(tr.rotation, t))), skewM(evalAnimated(tr.skew, t))), scaleM(s[0], s[1])), translate(-a[0], -a[1]));
}
export function worldMatrix(p: Project, l: Layer, t: number): Mat {
  let m = localMatrix(l, t), cur = l;
  for (let i = 0; i < p.layers.length; i++) {
    const par = cur.parent ? p.layers.find((x) => x.id === cur.parent) : undefined;
    if (!par) break;
    m = mul(localMatrix(par, t), m);
    cur = par;
  }
  return m;
}

/** Ukuran lokal layer (px) untuk gizmo/hit-test. Teks: perkiraan kasar; null/group: kotak 100². */
export function layerSize(l: Layer): Vec2 {
  const k = l.kind;
  switch (k.type) {
    case 'shape': return k.shape.type === 'rect' ? [k.shape.width, k.shape.height] : [k.shape.rx * 2, k.shape.ry * 2];
    case 'media': return [k.width, k.height];
    case 'text': return [k.fontSize * 0.6 * k.content.length, k.fontSize * 1.2];
    default: return [100, 100];
  }
}
