import { cubicBezier, EASING_PRESETS, toBezier, type BezierEasing } from './easing';
import type { Easing } from './types';

/**
 * Graph editor kecepatan/nilai satu segmen: dua handle bezier (P1, P2) di kotak 0..1.
 * x dibatasi [0,1] (waktu monoton), y bebas [-0.6, 1.6] ⇒ overshoot/bounce.
 */
export class CurveEditor {
  private e: BezierEasing = toBezier({ type: 'linear' });
  private active: 1 | 2 | null = null;
  private pad = 24;
  private ctx: CanvasRenderingContext2D;
  readonly yMin = -0.6;
  readonly yMax = 1.6;

  constructor(private canvas: HTMLCanvasElement, private onChange: (e: Easing, final: boolean) => void) {
    this.ctx = canvas.getContext('2d')!;
    canvas.addEventListener('pointerdown', (ev) => {
      const h1 = this.toPx(this.e.x1, this.e.y1), h2 = this.toPx(this.e.x2, this.e.y2);
      const px = this.px(ev);
      const d1 = Math.hypot(px[0] - h1[0], px[1] - h1[1]), d2 = Math.hypot(px[0] - h2[0], px[1] - h2[1]);
      if (Math.min(d1, d2) < 16) { this.active = d1 <= d2 ? 1 : 2; canvas.setPointerCapture(ev.pointerId); }
    });
    canvas.addEventListener('pointermove', (ev) => {
      if (!this.active) return;
      const [x, y] = this.fromPx(ev);
      const cx = Math.min(1, Math.max(0, x)), cy = Math.min(this.yMax, Math.max(this.yMin, y));
      this.e = this.active === 1 ? { ...this.e, x1: cx, y1: cy } : { ...this.e, x2: cx, y2: cy };
      this.draw(); this.onChange(this.e, false);
    });
    canvas.addEventListener('pointerup', () => { if (this.active) { this.active = null; this.onChange(this.e, true); } });
    this.draw();
  }

  setEasing(e: Easing) { this.e = toBezier(e); this.draw(); }
  setPreset(name: keyof typeof EASING_PRESETS) { const p = EASING_PRESETS[name]; this.e = toBezier(p); this.draw(); this.onChange(p, true); }

  private px(ev: PointerEvent): [number, number] {
    const r = this.canvas.getBoundingClientRect();
    return [((ev.clientX - r.left) / r.width) * this.canvas.width, ((ev.clientY - r.top) / r.height) * this.canvas.height];
  }
  private toPx(x: number, y: number): [number, number] {
    const { width: w, height: h } = this.canvas, p = this.pad;
    return [p + x * (w - 2 * p), p + (1 - (y - this.yMin) / (this.yMax - this.yMin)) * (h - 2 * p)];
  }
  private fromPx(ev: PointerEvent): [number, number] {
    const [px, py] = this.px(ev), { width: w, height: h } = this.canvas, p = this.pad;
    return [(px - p) / (w - 2 * p), this.yMin + (1 - (py - p) / (h - 2 * p)) * (this.yMax - this.yMin)];
  }

  draw() {
    const c = this.ctx, { width: w, height: h } = this.canvas, { x1, y1, x2, y2 } = this.e;
    c.clearRect(0, 0, w, h);
    c.strokeStyle = '#333'; c.lineWidth = 1;
    for (const y of [0, 1]) { const [a, b] = this.toPx(0, y), [d, f] = this.toPx(1, y); c.beginPath(); c.moveTo(a, b); c.lineTo(d, f); c.stroke(); }
    // kurva: sampel p→cubicBezier(p), identik dengan evaluator Rust
    c.strokeStyle = '#4da3ff'; c.lineWidth = 2; c.beginPath();
    for (let i = 0; i <= 80; i++) { const p = i / 80, [x, y] = this.toPx(p, cubicBezier(x1, y1, x2, y2, p)); i ? c.lineTo(x, y) : c.moveTo(x, y); }
    c.stroke();
    // handle
    const p0 = this.toPx(0, 0), p3 = this.toPx(1, 1), h1 = this.toPx(x1, y1), h2 = this.toPx(x2, y2);
    c.strokeStyle = '#888'; c.lineWidth = 1;
    c.beginPath(); c.moveTo(...p0); c.lineTo(...h1); c.moveTo(...p3); c.lineTo(...h2); c.stroke();
    c.fillStyle = '#ffb454';
    for (const q of [h1, h2]) { c.beginPath(); c.arc(q[0], q[1], 7, 0, Math.PI * 2); c.fill(); }
  }
}
