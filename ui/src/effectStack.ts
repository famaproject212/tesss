import type { EditorStore } from './store';
import { findAnimated } from './props';
import type { Animated, Effect, EffectType, Layer } from './types';

const a = (base: number): Animated<number> => ({ base, keys: [] });

interface ParamDef { key: string; label: string; min: number; max: number; step: number }
interface EffectDef { label: string; params: ParamDef[]; make: () => Record<string, unknown> & { type: EffectType } }

/** Registry efek: sumber metadata UI + default. Tambah efek baru di sini (dan di Rust). */
export const EFFECTS: Record<EffectType, EffectDef> = {
  shake: {
    label: 'Shake',
    params: [
      { key: 'amplitude', label: 'Amplitude (px)', min: 0, max: 200, step: 0.5 },
      { key: 'frequency', label: 'Frequency (Hz)', min: 0, max: 30, step: 0.1 },
      { key: 'rotation', label: 'Rotation (°)', min: 0, max: 45, step: 0.1 },
    ],
    make: () => ({ type: 'shake', amplitude: a(12), frequency: a(6), rotation: a(2), seed: 1 }),
  },
  wave: {
    label: 'Turbulent Displace',
    params: [
      { key: 'amount', label: 'Amount (px)', min: 0, max: 200, step: 0.5 },
      { key: 'size', label: 'Size (px)', min: 4, max: 600, step: 1 },
      { key: 'evolution', label: 'Evolution', min: 0, max: 50, step: 0.05 },
    ],
    make: () => ({ type: 'wave', amount: a(20), size: a(120), evolution: a(0), octaves: 2, seed: 7 }),
  },
  colorGrade: {
    label: 'Color / Exposure',
    params: [
      { key: 'exposure', label: 'Exposure (EV)', min: -5, max: 5, step: 0.05 },
      { key: 'contrast', label: 'Contrast', min: 0.2, max: 3, step: 0.01 },
      { key: 'saturation', label: 'Saturation', min: 0, max: 3, step: 0.01 },
    ],
    make: () => ({ type: 'colorGrade', exposure: a(0), contrast: a(1), saturation: a(1) }),
  },
  glow: {
    label: 'Glow',
    params: [
      { key: 'threshold', label: 'Threshold', min: 0, max: 2, step: 0.01 },
      { key: 'radius', label: 'Radius (px)', min: 1, max: 200, step: 1 },
      { key: 'intensity', label: 'Intensity', min: 0, max: 5, step: 0.05 },
    ],
    make: () => ({ type: 'glow', threshold: a(0.6), radius: a(40), intensity: a(1) }),
  },
  tileMirror: {
    label: 'Tile / Mirror',
    params: [
      { key: 'cols', label: 'Columns', min: 1, max: 12, step: 0.01 },
      { key: 'rows', label: 'Rows', min: 1, max: 12, step: 0.01 },
    ],
    make: () => ({ type: 'tileMirror', mode: 'tile', cols: a(2), rows: a(2), mirrorEdges: true }),
  },
  rgbSplit: {
    label: 'RGB Split',
    params: [
      { key: 'amount', label: 'Amount (px)', min: 0, max: 80, step: 0.1 },
      { key: 'angle', label: 'Angle (°)', min: -180, max: 180, step: 1 },
    ],
    make: () => ({ type: 'rgbSplit', amount: a(6), angle: a(0) }),
  },
};

export const createEffect = (type: EffectType): Effect =>
  ({ id: crypto.randomUUID(), enabled: true, ...EFFECTS[type].make() }) as Effect;

/** Operasi stack efek → command ke engine (urutan array = urutan eksekusi pipeline). */
export class EffectStackController {
  constructor(private store: EditorStore) {}
  add(layerId: string, type: EffectType) { return this.store.dispatch({ type: 'addEffect', layerId, effect: createEffect(type) }); }
  remove(layerId: string, effectId: string) { return this.store.dispatch({ type: 'removeEffect', layerId, effectId }); }
  move(layerId: string, effectId: string, newIndex: number) { return this.store.dispatch({ type: 'reorderEffect', layerId, effectId, newIndex }); }
  toggle(layerId: string, effectId: string, enabled: boolean) { return this.store.dispatch({ type: 'setEffectEnabled', layerId, effectId, enabled }); }
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...kids: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const n = Object.assign(document.createElement(tag), props);
  n.append(...kids);
  return n;
}

/** Panel Inspector sederhana berbasis DOM (re-render penuh saat layer/efek berubah). */
export function renderEffectStack(root: HTMLElement, store: EditorStore): () => void {
  const ctl = new EffectStackController(store);
  const paint = () => {
    const layer: Layer | undefined = store.selected;
    root.replaceChildren();
    if (!layer) { root.append('Pilih layer'); return; }

    const picker = el('select');
    picker.append(el('option', { value: '', textContent: '+ Tambah efek…' }));
    for (const [type, d] of Object.entries(EFFECTS)) picker.append(el('option', { value: type, textContent: d.label }));
    picker.onchange = () => { if (picker.value) void ctl.add(layer.id, picker.value as EffectType); };
    root.append(picker);

    layer.effects.forEach((fx, i) => {
      const def = EFFECTS[fx.type];
      const on = el('input', { type: 'checkbox', checked: fx.enabled });
      on.onchange = () => void ctl.toggle(layer.id, fx.id, on.checked);
      const up = el('button', { textContent: '↑', disabled: i === 0 });
      up.onclick = () => void ctl.move(layer.id, fx.id, i - 1);
      const down = el('button', { textContent: '↓', disabled: i === layer.effects.length - 1 });
      down.onclick = () => void ctl.move(layer.id, fx.id, i + 1);
      const del = el('button', { textContent: '✕' });
      del.onclick = () => void ctl.remove(layer.id, fx.id);
      const box = el('div', { className: 'fx' }, el('div', {}, on, el('b', { textContent: def.label }), up, down, del));

      for (const p of def.params) {
        const target = { kind: 'effectParam', effectId: fx.id, param: p.key } as const;
        const anim = findAnimated(layer, target) as Animated<number>;
        const value = anim.keys.length ? anim.keys.reduce((best, k) => (Math.abs(k.t - store.state.playhead) < Math.abs(best.t - store.state.playhead) ? k : best)).value : anim.base;
        const slider = el('input', { type: 'range', min: String(p.min), max: String(p.max), step: String(p.step), value: String(value) });
        slider.oninput = () => store.setProp(layer.id, target, Number(slider.value));  // auto-key + throttle
        const hasKeyHere = anim.keys.some((k) => Math.abs(k.t - Math.round(store.state.playhead)) < 1e-6);
        const diamond = el('button', { textContent: hasKeyHere ? '◆' : '◇' });
        diamond.onclick = () => void store.toggleKey(layer.id, target);
        box.append(el('label', {}, `${p.label} `, slider, diamond));
      }
      root.append(box);
    });
  };

  paint();
  // Render ulang hanya saat layer terpilih / daftar efek / playhead (untuk diamond) berubah — bukan tiap frame playback.
  return store.subscribe((s, prev) => {
    if (s.playing) return;
    if (s.selection !== prev.selection || s.project !== prev.project || Math.round(s.playhead) !== Math.round(prev.playhead)) paint();
  });
}
