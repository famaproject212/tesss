import { listTargets, targetsWithKeyAt } from './props';
import type { EditorStore } from './store';
import type { Layer } from './types';

const HEADER_W = 190, RULER_H = 26, ROW_H = 28, EDGE = 6, KEY_R = 6;

type Hit =
  | { k: 'ruler' }
  | { k: 'toggle'; id: string; which: 'visible' | 'locked' | 'solo' }
  | { k: 'key'; id: string; t: number }
  | { k: 'edge'; id: string; side: 'in' | 'out' }
  | { k: 'bar'; id: string }
  | { k: 'row'; id: string }
  | { k: 'none' };

type Drag =
  | { k: 'scrub' }
  | { k: 'key'; id: string; t0: number; t1: number }
  | { k: 'edge'; id: string; side: 'in' | 'out'; t: number }
  | { k: 'bar'; id: string; grabOffset: number; inP: number; outP: number; dt: number };

/** Timeline multi-track berbasis canvas: ruler/scrub, bar layer (trim/geser), diamond keyframe, toggle visibility/lock/solo. */
export class TimelineView {
  private ctx: CanvasRenderingContext2D;
  private drag: Drag | null = null;
  private raf = 0;

  constructor(private canvas: HTMLCanvasElement, private store: EditorStore) {
    this.ctx = canvas.getContext('2d')!;
    store.subscribe(() => this.schedule());
    canvas.addEventListener('pointerdown', this.down);
    canvas.addEventListener('pointermove', this.move);
    canvas.addEventListener('pointerup', this.up);
    canvas.addEventListener('wheel', this.wheel, { passive: false });
    this.schedule();
  }

  // ── koordinat ──
  private x = (f: number) => HEADER_W + f * this.store.state.pxPerFrame - this.store.state.scrollX;
  private frameAt = (x: number) => (x - HEADER_W + this.store.state.scrollX) / this.store.state.pxPerFrame;
  private snap = (f: number) => Math.round(f);                       // snap ke frame bulat
  /** Layer ditampilkan terbalik: layer teratas di baris pertama. */
  private rows(): Layer[] { return [...this.store.state.project.layers].reverse(); }
  private rowY = (i: number) => RULER_H + i * ROW_H;

  private schedule() { if (!this.raf) this.raf = requestAnimationFrame(() => { this.raf = 0; this.draw(); }); }

  // ── gambar ──
  draw() {
    const c = this.ctx, { width: W, height: H } = this.canvas, st = this.store.state, fps = st.project.fps;
    c.clearRect(0, 0, W, H);
    c.font = '11px system-ui'; c.textBaseline = 'middle';

    // ruler: pilih langkah tick agar jarak ≥ 60px
    const steps = [1, 2, 5, 10, 15, 30, 60, 150, 300, 900, 1800];
    const step = steps.find((s) => s * st.pxPerFrame >= 60) ?? 1800;
    c.fillStyle = '#1c1c20'; c.fillRect(0, 0, W, RULER_H);
    for (let f = Math.floor(this.frameAt(HEADER_W) / step) * step; this.x(f) < W; f += step) {
      if (this.x(f) < HEADER_W) continue;
      c.fillStyle = '#555'; c.fillRect(this.x(f), RULER_H - 8, 1, 8);
      c.fillStyle = '#aaa'; c.fillText(`${Math.floor(f / fps)}:${String(Math.round(f % fps)).padStart(2, '0')}`, this.x(f) + 3, 10);
    }

    this.rows().forEach((l, i) => {
      const y = this.rowY(i), sel = st.selection === l.id;
      c.fillStyle = sel ? '#26303d' : i % 2 ? '#18181b' : '#1b1b1f'; c.fillRect(0, y, W, ROW_H);

      // bar layer (pratinjau saat di-drag)
      let inP = l.inPoint, outP = l.outPoint;
      const d = this.drag;
      if (d?.k === 'edge' && d.id === l.id) { if (d.side === 'in') inP = d.t; else outP = d.t; }
      if (d?.k === 'bar' && d.id === l.id) { inP = d.inP + d.dt; outP = d.outP + d.dt; }
      c.globalAlpha = l.visible ? 1 : 0.35;
      c.fillStyle = ({ shape: '#3d6fb5', text: '#a8742f', media: '#3b8f6b', null: '#666', group: '#7b5bb0' } as const)[l.kind.type];
      c.fillRect(this.x(inP), y + 4, Math.max(2, this.x(outP) - this.x(inP)), ROW_H - 8);
      c.globalAlpha = 1;

      // keyframe (gabungan semua properti, unik per waktu)
      const times = new Set<number>();
      listTargets(l).forEach(({ anim }) => anim.keys.forEach((k: { t: number }) => times.add(k.t)));
      for (const t of times) {
        const ghost = d?.k === 'key' && d.id === l.id && d.t0 === t;
        const tx = this.x(ghost ? d.t1 : t), isSel = st.selectedKey?.layerId === l.id && Math.abs(st.selectedKey.t - t) < 1e-6;
        c.fillStyle = isSel ? '#ffb454' : '#fff';
        c.beginPath(); c.moveTo(tx, y + ROW_H / 2 - KEY_R); c.lineTo(tx + KEY_R, y + ROW_H / 2);
        c.lineTo(tx, y + ROW_H / 2 + KEY_R); c.lineTo(tx - KEY_R, y + ROW_H / 2); c.closePath(); c.fill();
      }

      // header (di atas bar agar tidak tertimpa saat scroll)
      c.fillStyle = sel ? '#26303d' : '#202024'; c.fillRect(0, y, HEADER_W, ROW_H);
      c.fillStyle = l.parent ? '#9ab' : '#ddd'; c.fillText((l.parent ? '↳ ' : '') + l.name, 8, y + ROW_H / 2);
      (['visible', 'locked', 'solo'] as const).forEach((w, j) => {
        c.fillStyle = l[w] ? (w === 'visible' ? '#6c6' : '#fc6') : '#444';
        c.fillText(w === 'visible' ? '●' : w === 'locked' ? '🔒' : 'S', HEADER_W - 66 + j * 22, y + ROW_H / 2);
      });
    });

    // playhead
    const px = this.x(st.playhead);
    c.strokeStyle = '#ff4d4d'; c.lineWidth = 1.5;
    c.beginPath(); c.moveTo(px, 0); c.lineTo(px, H); c.stroke();
  }

  // ── hit test (prioritas: toggle > key > edge > bar) ──
  private hit(mx: number, my: number): Hit {
    if (my < RULER_H) return { k: 'ruler' };
    const l = this.rows()[Math.floor((my - RULER_H) / ROW_H)];
    if (!l) return { k: 'none' };
    if (mx < HEADER_W) {
      const j = Math.floor((mx - (HEADER_W - 77)) / 22);
      return j >= 0 && j < 3 ? { k: 'toggle', id: l.id, which: (['visible', 'locked', 'solo'] as const)[j] } : { k: 'row', id: l.id };
    }
    const times = new Set<number>();
    listTargets(l).forEach(({ anim }) => anim.keys.forEach((k: { t: number }) => times.add(k.t)));
    for (const t of times) if (Math.abs(this.x(t) - mx) <= KEY_R + 2) return { k: 'key', id: l.id, t };
    if (Math.abs(this.x(l.inPoint) - mx) <= EDGE) return { k: 'edge', id: l.id, side: 'in' };
    if (Math.abs(this.x(l.outPoint) - mx) <= EDGE) return { k: 'edge', id: l.id, side: 'out' };
    if (mx > this.x(l.inPoint) && mx < this.x(l.outPoint)) return { k: 'bar', id: l.id };
    return { k: 'row', id: l.id };
  }

  private pos(e: PointerEvent): [number, number] {
    const r = this.canvas.getBoundingClientRect();
    return [((e.clientX - r.left) / r.width) * this.canvas.width, ((e.clientY - r.top) / r.height) * this.canvas.height];
  }

  private down = (e: PointerEvent) => {
    const [mx, my] = this.pos(e), h = this.hit(mx, my), s = this.store, layer = 'id' in h ? s.layer(h.id) : undefined;
    this.canvas.setPointerCapture(e.pointerId);
    if (h.k === 'ruler') { this.drag = { k: 'scrub' }; s.seek(this.snap(this.frameAt(mx))); return; }
    if (!layer) { s.select(null); return; }
    s.select(layer.id);
    if (h.k === 'toggle') { void s.dispatch({ type: 'setLayerFlags', id: layer.id, [h.which]: !layer[h.which] }); return; }
    if (layer.locked) return;                                  // layer terkunci: tidak bisa diedit
    if (h.k === 'key') {
      const target = targetsWithKeyAt(layer, h.t)[0];
      s.patch({ selectedKey: target ? { layerId: layer.id, t: h.t, target } : null });
      this.drag = { k: 'key', id: layer.id, t0: h.t, t1: h.t };
    } else if (h.k === 'edge') this.drag = { k: 'edge', id: layer.id, side: h.side, t: h.side === 'in' ? layer.inPoint : layer.outPoint };
    else if (h.k === 'bar') this.drag = { k: 'bar', id: layer.id, grabOffset: this.frameAt(mx), inP: layer.inPoint, outP: layer.outPoint, dt: 0 };
  };

  private move = (e: PointerEvent) => {
    const d = this.drag;
    if (!d) return;
    const [mx] = this.pos(e), f = this.snap(this.frameAt(mx)), { project } = this.store.state;
    if (d.k === 'scrub') this.store.seek(f);
    else if (d.k === 'key') d.t1 = Math.max(0, f);
    else if (d.k === 'edge') {
      const l = this.store.layer(d.id)!;
      d.t = d.side === 'in' ? Math.min(f, l.outPoint - 1) : Math.max(f, l.inPoint + 1);
    } else d.dt = Math.round(this.frameAt(mx) - d.grabOffset);
    void project;
    this.schedule();
  };

  private up = () => {
    const d = this.drag;
    this.drag = null;
    if (!d || d.k === 'scrub') return;
    const l = this.store.layer(d.id);
    if (!l) return;
    if (d.k === 'key' && d.t1 !== d.t0) {
      // pindahkan keyframe di SEMUA properti yang punya key pada waktu itu (satu diamond = satu momen)
      for (const target of targetsWithKeyAt(l, d.t0)) void this.store.dispatch({ type: 'moveKeyframe', layerId: l.id, target, from: d.t0, to: d.t1 });
      this.store.patch({ selectedKey: this.store.state.selectedKey && { ...this.store.state.selectedKey, t: d.t1 } });
    } else if (d.k === 'edge') {
      const inP = d.side === 'in' ? d.t : l.inPoint, outP = d.side === 'out' ? d.t : l.outPoint;
      void this.store.dispatch({ type: 'setTiming', id: l.id, inPoint: inP, outPoint: outP });
    } else if (d.k === 'bar' && d.dt !== 0) {
      // Catatan: keyframe tidak ikut bergeser (waktu absolut). Opsi "ripple keys" = roadmap.
      void this.store.dispatch({ type: 'setTiming', id: l.id, inPoint: d.inP + d.dt, outPoint: d.outP + d.dt });
    }
  };

  private wheel = (e: WheelEvent) => {
    e.preventDefault();
    const st = this.store.state;
    if (e.ctrlKey || e.metaKey) {                                // zoom di sekitar kursor
      const mx = this.pos(e as unknown as PointerEvent)[0], f = this.frameAt(mx);
      const ppf = Math.min(80, Math.max(0.5, st.pxPerFrame * Math.exp(-e.deltaY * 0.0015)));
      this.store.patch({ pxPerFrame: ppf, scrollX: Math.max(0, f * ppf - (mx - HEADER_W)) });
    } else this.store.patch({ scrollX: Math.max(0, st.scrollX + (e.deltaX || e.deltaY)) });
  };
}
