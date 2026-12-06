import { TauriBridge } from './bridge';
import { CurveEditor } from './curveEditor';
import { createEffect, renderEffectStack } from './effectStack';
import { EditorStore } from './store';
import { TimelineView } from './timeline';
import type { Animated, Layer, Project } from './types';
import { Viewport } from './viewport';

const anim = <T>(base: T, keys: Animated<T>['keys'] = []): Animated<T> => ({ base, keys });
const ease = { type: 'bezier', x1: 0.42, y1: 0, x2: 0.58, y2: 1 } as const;

/** Proyek contoh: kotak biru melompat (keyframe posisi) + Shake & Glow, dengan null object sebagai parent. */
function sampleProject(): Project {
  const base = (id: string, name: string, kind: Layer['kind'], pos: [number, number]): Layer => ({
    id, name, kind, parent: null, inPoint: 0, outPoint: 150, visible: true, locked: false, solo: false, blend: 'normal',
    transform: { anchor: anim([0, 0]), position: anim(pos), scale: anim([1, 1]), rotation: anim(0), skew: anim(0), opacity: anim(1) },
    effects: [], mask: null,
  });
  const nul = base('ctrl', 'Controller', { type: 'null' }, [960, 540]);
  nul.transform.rotation = anim(0, [{ t: 0, value: 0, easing: ease }, { t: 120, value: 360, easing: ease }]);
  const box = base('box', 'Kotak', { type: 'shape', shape: { type: 'rect', width: 260, height: 260, radius: 40 }, fill: anim([0.2, 0.55, 1, 1]) }, [300, 0]);
  box.parent = 'ctrl';
  box.effects = [createEffect('glow'), createEffect('shake')];
  box.blend = 'add';
  return {
    version: 1, name: 'Demo', width: 1920, height: 1080, fps: 30, duration: 150, background: [0.04, 0.04, 0.07, 1],
    motionBlur: { enabled: false, samples: 8, shutterAngle: 180 }, layers: [nul, box],
  };
}

async function boot() {
  const bridge = new TauriBridge();
  const project = await bridge.loadProject(sampleProject());
  const store = new EditorStore(bridge, project);

  const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
  new Viewport($('preview'), $('overlay'), store);
  new TimelineView($('timeline'), store);
  renderEffectStack($('inspector'), store);

  // Graph editor: mengubah easing keyframe terpilih. Selama drag handle: coalesce ⇒ 1 langkah undo.
  const curve = new CurveEditor($('curve'), (easing, final) => {
    const k = store.state.selectedKey;
    if (k) void store.setKeyEasing(k, easing, final ? undefined : `curve:${k.layerId}:${k.t}`);
  });
  store.subscribe((s, p) => {
    if (s.selectedKey === p.selectedKey && s.project === p.project) return;
    const k = s.selectedKey, layer = store.layer(k?.layerId ?? null);
    const key = k && layer && layer.transform && (k.target.kind === 'transform' ? layer.transform[k.target.prop] : undefined)?.keys.find((x) => Math.abs(x.t - k.t) < 1e-6);
    if (key) curve.setEasing(key.easing);
  });

  addEventListener('keydown', (e) => {
    const mod = e.ctrlKey || e.metaKey, tag = (e.target as HTMLElement).tagName;
    if (tag === 'INPUT' || tag === 'SELECT') return;
    if (e.code === 'Space') { e.preventDefault(); store.togglePlay(); }
    else if (mod && e.key === 'z') { e.preventDefault(); void (e.shiftKey ? store.redo() : store.undo()); }
    else if (e.key === 's') void store.splitSelected();
    else if (e.key === 'k' && store.state.selection) void store.toggleKey(store.state.selection, { kind: 'transform', prop: 'position' });
    else if (e.key === 'ArrowRight') store.seek(Math.round(store.state.playhead) + 1);
    else if (e.key === 'ArrowLeft') store.seek(Math.round(store.state.playhead) - 1);
  });

  $('export').onclick = async () => {
    const p = store.state.project;
    const id = await bridge.startExport({ width: p.width, height: p.height, fps: p.fps, startFrame: 0, endFrame: Math.floor(p.duration), output: 'out.mp4', codec: { type: 'h264', crf: 18 } });
    const timer = setInterval(async () => {
      const pr = await bridge.exportStatus(id);
      if (!pr) return clearInterval(timer);
      $('export').textContent = pr.status.state === 'running' ? `Export ${Math.round((pr.written / pr.total) * 100)}%` : pr.status.state;
      if (pr.status.state !== 'running') clearInterval(timer);
    }, 250);
  };
}
void boot();
