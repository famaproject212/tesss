import type { Easing } from './types';

// Harus identik dengan Rust (easing.rs) agar kurva di editor = hasil render.
const bez = (a: number, b: number, s: number) => { const u = 1 - s; return 3 * u * u * s * a + 3 * u * s * s * b + s * s * s; };
const dbez = (a: number, b: number, s: number) => { const u = 1 - s; return 3 * u * u * a + 6 * u * s * (b - a) + 3 * s * s * (1 - b); };

export function cubicBezier(x1: number, y1: number, x2: number, y2: number, p: number): number {
  if (p <= 0) return 0;
  if (p >= 1) return 1;
  x1 = Math.min(1, Math.max(0, x1)); x2 = Math.min(1, Math.max(0, x2));
  let s = p;
  for (let i = 0; i < 8; i++) {                       // Newton-Raphson
    const err = bez(x1, x2, s) - p;
    if (Math.abs(err) < 1e-6) return bez(y1, y2, s);
    const d = dbez(x1, x2, s);
    if (Math.abs(d) < 1e-6) break;
    s -= err / d;
  }
  let lo = 0, hi = 1; s = p;                           // fallback bisection
  for (let i = 0; i < 32; i++) { if (bez(x1, x2, s) < p) lo = s; else hi = s; s = (lo + hi) / 2; }
  return bez(y1, y2, s);
}

export function applyEasing(e: Easing, p: number): number {
  switch (e.type) {
    case 'hold': return p >= 1 ? 1 : 0;
    case 'linear': return p;
    case 'smoothstep': return p * p * (3 - 2 * p);
    case 'bezier': return cubicBezier(e.x1, e.y1, e.x2, e.y2, p);
  }
}

export type BezierEasing = Extract<Easing, { type: 'bezier' }>;
/** Representasi bezier untuk editor. Smoothstep ≡ bezier(1/3,0,2/3,1) (3t²−2t³ persis). */
export function toBezier(e: Easing): BezierEasing {
  switch (e.type) {
    case 'bezier': return e;
    case 'smoothstep': return { type: 'bezier', x1: 1 / 3, y1: 0, x2: 2 / 3, y2: 1 };
    default: return { type: 'bezier', x1: 0, y1: 0, x2: 1, y2: 1 };
  }
}

export const EASING_PRESETS: Record<string, Easing> = {
  Linear: { type: 'linear' },
  Hold: { type: 'hold' },
  'Ease In': { type: 'bezier', x1: 0.42, y1: 0, x2: 1, y2: 1 },
  'Ease Out': { type: 'bezier', x1: 0, y1: 0, x2: 0.58, y2: 1 },
  'Ease In Out': { type: 'bezier', x1: 0.42, y1: 0, x2: 0.58, y2: 1 },
  'Back Out': { type: 'bezier', x1: 0.34, y1: 1.56, x2: 0.64, y2: 1 },   // overshoot
  Smoothstep: { type: 'smoothstep' },
};
