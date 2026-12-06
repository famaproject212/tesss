import type { EditorStore } from './store';
import { apply, applyLinear, invert, layerSize, localMatrix, worldMatrix, type Mat } from './transform';
import { evalAnimated } from './transform';
import type { Layer, Vec2 } from './types';

type Drag =
  | { mode: 'move'; id: string; start: Vec2; pos0: Vec2; parentInv: Mat | null }
  | { mode: 'scale'; id: string; center: Vec2; d0: number; scale0: Vec2 }
  | { mode: 'rotate'; id: string; center: Vec2; a0: number; rot0: number };

/**
 * Viewport: menampilkan frame dari Rust + gizmo transform.
 * Anti-lag: hanya 1 render in-flight; permintaan baru menimpa yang tertunda (latest-wins), sehingga scrubbing cepat
 * tidak membuat antrean. Resolusi preview turun saat playback.
 */
export class Viewport {
  private inFlight = false;
  private dirty = false;
  private drag: Drag | null = null;
  private ov: CanvasRenderingContext2D;
  private cv: CanvasRenderingContext2D;

  constructor(private canvas: HTMLCanvasElement, private overlay: HTMLCanvasElement, private store: EditorStore) {
    this.cv = canvas.getContext('2d')!;
    this.ov = overlay.getContext('2d')!;
    const { width, height } = store.state.project;
    overlay.width = width; overlay.height = height;         // overlay bekerja di koordinat proyek
    store.subscribe((s, p) => {
      if (s.playhead !== p.playhead || s.project !== p.project) this.requestRender();
      this.drawGizmo();
    });
    overlay.addEventListener('pointerdown', this.down);
    overlay.addEventListener('pointermove', this.move);
    overlay.addEventListener('pointerup', this.up);
    this.requestRender();
  }

  requestRender() {
    this.dirty = true;
    if (!this.inFlight) void this.pump();
  }
  private previewScale(): number {
    const { project, playing } = this.store.state;
    const fit = (this.canvas.clientWidth * devicePixelRatio) / project.width || 0.5;
    return Math.max(0.1, Math.min(1, fit) * (playing ? 0.5 : 1));
  }
  private async pump() {
    this.inFlight = true;
    try {
      while (this.dirty) {
        this.dirty = false;
        const f = await this.store.bridge.renderPreview(this.store.state.playhead, this.previewScale());
        if (this.canvas.width !== f.width || this.canvas.height !== f.height) { this.canvas.width = f.width; this.canvas.height = f.height; }
        this.cv.putImageData(new ImageData(f.rgba as Uint8ClampedArray<ArrayBuffer>, f.width, f.height), 0, 0);
      }
    } finally { this.inFlight = false; }
  }

  // ── Gizmo ──
  private geometry(l: Layer) {
    const { project, playhead: t } = this.store.state;
    const w = worldMatrix(project, l, t);
    const [sw, sh] = layerSize(l);
    const corners = ([[-sw / 2, -sh / 2], [sw / 2, -sh / 2], [sw / 2, sh / 2], [-sw / 2, sh / 2]] as Vec2[]).map((c) => apply(w, c));
    const center = apply(w, evalAnimated(l.transform.anchor, t));
    const top = apply(w, [0, -sh / 2]);
    const dir: Vec2 = [top[0] - center[0], top[1] - center[1]];
    const len = Math.hypot(...dir) || 1;
    const rotHandle: Vec2 = [top[0] + (dir[0] / len) * 40, top[1] + (dir[1] / len) * 40];
    return { w, corners, center, rotHandle };
  }
  private drawGizmo() {
    const { width, height } = this.store.state.project;
    this.ov.clearRect(0, 0, width, height);
    const l = this.store.selected;
    if (!l || !l.visible) return;
    const g = this.geometry(l);
    this.ov.lineWidth = 2; this.ov.strokeStyle = '#4da3ff'; this.ov.fillStyle = '#fff';
    this.ov.beginPath();
    g.corners.forEach((c, i) => (i ? this.ov.lineTo(c[0], c[1]) : this.ov.moveTo(c[0], c[1])));
    this.ov.closePath(); this.ov.stroke();
    for (const c of [...g.corners, g.rotHandle]) { this.ov.beginPath(); this.ov.arc(c[0], c[1], 8, 0, Math.PI * 2); this.ov.fill(); this.ov.stroke(); }
  }
  private toProject(e: PointerEvent): Vec2 {
    const r = this.overlay.getBoundingClientRect(), p = this.store.state.project;
    return [((e.clientX - r.left) / r.width) * p.width, ((e.clientY - r.top) / r.height) * p.height];
  }
  private hitLayer(p: Vec2): Layer | undefined {
    const { project, playhead: t } = this.store.state;
    for (let i = project.layers.length - 1; i >= 0; i--) {   // dari atas ke bawah
      const l = project.layers[i];
      if (!l.visible || l.locked || l.kind.type === 'null' || t < l.inPoint || t >= l.outPoint) continue;
      const inv = invert(worldMatrix(project, l, t));
      if (!inv) continue;
      const q = apply(inv, p), [sw, sh] = layerSize(l);
      if (Math.abs(q[0]) <= sw / 2 && Math.abs(q[1]) <= sh / 2) return l;
    }
  }

  private down = (e: PointerEvent) => {
    const p = this.toProject(e), { project, playhead: t } = this.store.state;
    const sel = this.store.selected;
    const hitR = 14 * (project.width / this.overlay.getBoundingClientRect().width);   // radius klik konstan di layar
    if (sel && !sel.locked) {
      const g = this.geometry(sel);
      const near = (q: Vec2) => Math.hypot(q[0] - p[0], q[1] - p[1]) < hitR;
      if (near(g.rotHandle)) {
        this.drag = { mode: 'rotate', id: sel.id, center: g.center, a0: Math.atan2(p[1] - g.center[1], p[0] - g.center[0]), rot0: evalAnimated(sel.transform.rotation, t) };
      } else if (g.corners.some(near)) {
        this.drag = { mode: 'scale', id: sel.id, center: g.center, d0: Math.hypot(p[0] - g.center[0], p[1] - g.center[1]) || 1, scale0: evalAnimated(sel.transform.scale, t) };
      }
    }
    if (!this.drag) {
      const hit = this.hitLayer(p);
      this.store.select(hit?.id ?? null);
      if (hit) {
        const par = hit.parent ? project.layers.find((l) => l.id === hit.parent) : undefined;
        this.drag = { mode: 'move', id: hit.id, start: p, pos0: evalAnimated(hit.transform.position, t), parentInv: par ? invert(worldMatrix(project, par, t)) : null };
      }
    }
    if (this.drag) this.overlay.setPointerCapture(e.pointerId);
  };

  private move = (e: PointerEvent) => {
    const d = this.drag;
    if (!d) return;
    const p = this.toProject(e);
    if (d.mode === 'move') {
      let delta: Vec2 = [p[0] - d.start[0], p[1] - d.start[1]];
      if (d.parentInv) delta = applyLinear(d.parentInv, delta);        // delta layar → ruang parent
      this.store.setProp(d.id, { kind: 'transform', prop: 'position' }, [d.pos0[0] + delta[0], d.pos0[1] + delta[1]]);
    } else if (d.mode === 'scale') {
      const k = Math.hypot(p[0] - d.center[0], p[1] - d.center[1]) / d.d0;   // skala seragam dari jarak ke pivot
      this.store.setProp(d.id, { kind: 'transform', prop: 'scale' }, [d.scale0[0] * k, d.scale0[1] * k]);
    } else {
      const a = Math.atan2(p[1] - d.center[1], p[0] - d.center[0]);
      this.store.setProp(d.id, { kind: 'transform', prop: 'rotation' }, d.rot0 + ((a - d.a0) * 180) / Math.PI);
    }
  };
  private up = () => { this.drag = null; };
}

export { localMatrix };
