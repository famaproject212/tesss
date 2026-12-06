import type { EngineBridge } from './bridge';
import { currentValue, findAnimated, sameTarget } from './props';
import type { Command, Layer, Project, PropTarget, PropValue } from './types';

export interface SelectedKey { layerId: string; t: number; target: PropTarget }
export interface EditorState {
  project: Project;
  playhead: number;          // frame (boleh pecahan saat playback)
  playing: boolean;
  selection: string | null;  // id layer
  selectedKey: SelectedKey | null;
  pxPerFrame: number;        // zoom timeline
  scrollX: number;           // px
}
type Listener = (s: EditorState, prev: EditorState) => void;

/**
 * Store reaktif minimal. Aturan: state proyek HANYA berubah lewat respons engine (single source of truth di Rust);
 * state UI murni (playhead, zoom, seleksi) hidup di sini.
 */
export class EditorStore {
  private s: EditorState;
  private listeners = new Set<Listener>();
  private queue: Promise<unknown> = Promise.resolve();   // serialisasi command ⇒ urutan terjaga
  private pending = new Map<string, { layerId: string; target: PropTarget; value: PropValue }>();
  private flushRaf = 0;
  private playRaf = 0;

  constructor(readonly bridge: EngineBridge, project: Project) {
    this.s = { project, playhead: 0, playing: false, selection: null, selectedKey: null, pxPerFrame: 6, scrollX: 0 };
  }

  get state(): EditorState { return this.s; }
  subscribe(l: Listener): () => void { this.listeners.add(l); return () => this.listeners.delete(l); }
  patch(p: Partial<EditorState>) {
    const prev = this.s;
    this.s = { ...prev, ...p };
    this.listeners.forEach((l) => l(this.s, prev));
  }

  layer(id: string | null): Layer | undefined { return id ? this.s.project.layers.find((l) => l.id === id) : undefined; }
  get selected(): Layer | undefined { return this.layer(this.s.selection); }

  // ── Engine ──
  dispatch(cmd: Command, coalesce?: string): Promise<void> {
    const run = this.queue.then(async () => this.patch({ project: await this.bridge.dispatch(cmd, coalesce) }));
    this.queue = run.catch((e) => console.error('[engine]', e));
    return this.queue as Promise<void>;
  }
  undo() { return this.enqueue(() => this.bridge.undo()); }
  redo() { return this.enqueue(() => this.bridge.redo()); }
  private enqueue(f: () => Promise<Project>) {
    this.queue = this.queue.then(async () => this.patch({ project: await f() })).catch((e) => console.error('[engine]', e));
    return this.queue;
  }

  // ── Playback ──
  seek(frame: number) {
    const f = Math.min(Math.max(0, frame), this.s.project.duration - 1);
    this.patch({ playhead: f });
  }
  play() {
    if (this.s.playing) return;
    this.patch({ playing: true });
    let last = performance.now();
    const tick = (now: number) => {
      if (!this.s.playing) return;
      const { fps, duration } = this.s.project;
      let f = this.s.playhead + ((now - last) / 1000) * fps; // jam dinding ⇒ tidak melenceng saat render lambat
      last = now;
      if (f >= duration - 1) f = 0;
      this.patch({ playhead: f });
      this.playRaf = requestAnimationFrame(tick);
    };
    this.playRaf = requestAnimationFrame(tick);
  }
  pause() { cancelAnimationFrame(this.playRaf); this.patch({ playing: false, playhead: Math.round(this.s.playhead) }); }
  togglePlay() { this.s.playing ? this.pause() : this.play(); }

  select(id: string | null) { this.patch({ selection: id, selectedKey: null }); }

  // ── Edit properti (auto-key) ──
  /**
   * Jika properti sudah punya keyframe ⇒ buat/ubah keyframe di playhead (perilaku Alight Motion);
   * jika belum ⇒ ubah nilai dasar. Throttle ke 1 command/frame-render agar drag tidak membanjiri IPC.
   */
  setProp(layerId: string, target: PropTarget, value: PropValue) {
    this.pending.set(`${layerId}|${JSON.stringify(target)}`, { layerId, target, value });
    if (this.flushRaf) return;
    this.flushRaf = requestAnimationFrame(() => {
      this.flushRaf = 0;
      const batch = [...this.pending.values()];
      this.pending.clear();
      for (const { layerId, target, value } of batch) this.commitProp(layerId, target, value, `edit:${layerId}`);
    });
  }
  private commitProp(layerId: string, target: PropTarget, value: PropValue, coalesce: string) {
    const layer = this.layer(layerId);
    const anim = layer && findAnimated(layer, target);
    if (!layer || layer.locked || !anim) return;
    if (anim.keys.length > 0) {
      return this.dispatch({ type: 'setKeyframe', layerId, target, t: Math.round(this.s.playhead), value }, coalesce);
    }
    return this.dispatch({ type: 'setBase', layerId, target, value }, coalesce);
  }

  /** Tombol diamond: toggle keyframe di playhead dengan nilai saat ini. */
  toggleKey(layerId: string, target: PropTarget) {
    const layer = this.layer(layerId);
    const anim = layer && findAnimated(layer, target);
    if (!layer || !anim) return;
    const t = Math.round(this.s.playhead);
    if (anim.keys.some((k: { t: number }) => Math.abs(k.t - t) < 1e-6)) {
      return this.dispatch({ type: 'removeKeyframe', layerId, target, t });
    }
    const value = currentValue(layer, target, t)!;
    return this.dispatch({ type: 'setKeyframe', layerId, target, t, value, easing: { type: 'bezier', x1: 0.42, y1: 0, x2: 0.58, y2: 1 } });
  }

  setKeyEasing(k: SelectedKey, easing: import('./types').Easing, coalesce?: string) {
    return this.dispatch({ type: 'setKeyEasing', layerId: k.layerId, target: k.target, t: k.t, easing }, coalesce);
  }

  splitSelected() {
    const l = this.selected, t = Math.round(this.s.playhead);
    if (!l || l.locked || !(l.inPoint < t && t < l.outPoint)) return;
    return this.dispatch({ type: 'splitLayer', id: l.id, at: t, newId: crypto.randomUUID() });
  }

  isSelectedKey(layerId: string, t: number, target?: PropTarget) {
    const k = this.s.selectedKey;
    return !!k && k.layerId === layerId && Math.abs(k.t - t) < 1e-6 && (!target || sameTarget(k.target, target));
  }
}
