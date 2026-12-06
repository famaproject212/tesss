import { evalAnimated } from './transform';
import type { Animated, Layer, PropTarget, PropValue, TransformProp } from './types';

export const TRANSFORM_PROPS: TransformProp[] = ['anchor', 'position', 'scale', 'rotation', 'skew', 'opacity'];

export const targetKey = (t: PropTarget) => (t.kind === 'transform' ? `t:${t.prop}` : `e:${t.effectId}:${t.param}`);
export const sameTarget = (a: PropTarget, b: PropTarget) => targetKey(a) === targetKey(b);

export function findAnimated(layer: Layer, t: PropTarget): Animated<any> | undefined {
  if (t.kind === 'transform') return layer.transform[t.prop];
  const e = layer.effects.find((x) => x.id === t.effectId) as unknown as Record<string, unknown> | undefined;
  const a = e?.[t.param] as Animated<number> | undefined;
  return a && typeof a === 'object' && 'keys' in a ? a : undefined;
}

export function currentValue(layer: Layer, t: PropTarget, frame: number): PropValue | undefined {
  const a = findAnimated(layer, t);
  return a ? (evalAnimated(a, frame) as PropValue) : undefined;
}

/** Semua properti animatable layer (transform + parameter efek) beserta datanya. */
export function listTargets(layer: Layer): { target: PropTarget; anim: Animated<any> }[] {
  const out: { target: PropTarget; anim: Animated<any> }[] = TRANSFORM_PROPS.map((prop) => ({
    target: { kind: 'transform', prop } as PropTarget, anim: layer.transform[prop],
  }));
  for (const e of layer.effects) {
    for (const [param, v] of Object.entries(e as unknown as Record<string, unknown>)) {
      if (v && typeof v === 'object' && 'keys' in (v as object)) {
        out.push({ target: { kind: 'effectParam', effectId: e.id, param }, anim: v as Animated<number> });
      }
    }
  }
  return out;
}

/** Target yang punya keyframe tepat di `t` (toleransi kecil). */
export const targetsWithKeyAt = (layer: Layer, t: number) =>
  listTargets(layer).filter(({ anim }) => anim.keys.some((k: { t: number }) => Math.abs(k.t - t) < 1e-6)).map((x) => x.target);
