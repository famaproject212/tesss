//! Engine = satu-satunya sumber kebenaran state proyek. UI mengirim `Command` (JSON), engine menerapkan secara
//! atomik di salinan proyek, menyimpan snapshot untuk undo/redo, dan mengembalikan snapshot terbaru.
//! `Arc<Project>` membuat snapshot murah untuk dibagi ke thread render/export tanpa lock panjang.
use crate::{
    animated::Animated,
    easing::Easing,
    effects::Effect,
    math::Vec2,
    model::*,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum TransformProp { Anchor, Position, Scale, Rotation, Skew, Opacity }

/// Alamat properti animatable di dalam sebuah layer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PropTarget {
    Transform { prop: TransformProp },
    EffectParam { effect_id: String, param: String },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(untagged)]
pub enum PropValue { Scalar(f32), Vec2(Vec2) }

enum PropRef<'a> { S(&'a mut Animated<f32>), V(&'a mut Animated<Vec2>) }

macro_rules! with_anim {
    ($r:expr, $a:ident => $body:expr) => {
        match $r { PropRef::S($a) => $body, PropRef::V($a) => $body }
    };
}

fn resolve<'a>(layer: &'a mut Layer, target: &PropTarget) -> Result<PropRef<'a>, String> {
    match target {
        PropTarget::Transform { prop } => {
            let t = &mut layer.transform;
            Ok(match prop {
                TransformProp::Anchor => PropRef::V(&mut t.anchor),
                TransformProp::Position => PropRef::V(&mut t.position),
                TransformProp::Scale => PropRef::V(&mut t.scale),
                TransformProp::Rotation => PropRef::S(&mut t.rotation),
                TransformProp::Skew => PropRef::S(&mut t.skew),
                TransformProp::Opacity => PropRef::S(&mut t.opacity),
            })
        }
        PropTarget::EffectParam { effect_id, param } => {
            let e = layer.effects.iter_mut().find(|e| &e.id == effect_id).ok_or("effect not found")?;
            let p = e.kind.processor_mut().param_mut(param).ok_or("unknown effect param")?;
            Ok(PropRef::S(p))
        }
    }
}

impl PropRef<'_> {
    fn set_key(&mut self, t: f64, v: PropValue, e: Option<Easing>) -> Result<(), String> {
        match (self, v) {
            (PropRef::S(a), PropValue::Scalar(x)) => { a.set_key(t, x, e); Ok(()) }
            (PropRef::V(a), PropValue::Vec2(x)) => { a.set_key(t, x, e); Ok(()) }
            _ => Err("value type mismatch".into()),
        }
    }
    fn set_base(&mut self, v: PropValue) -> Result<(), String> {
        match (self, v) {
            (PropRef::S(a), PropValue::Scalar(x)) => { a.base = x; Ok(()) }
            (PropRef::V(a), PropValue::Vec2(x)) => { a.base = x; Ok(()) }
            _ => Err("value type mismatch".into()),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Command {
    AddLayer { layer: Layer, index: Option<usize> },
    RemoveLayer { id: String },
    ReorderLayer { id: String, new_index: usize },
    /// Escape hatch untuk properti non-animatable (teks, mask, kind). Jangan dipakai untuk drag kontinu.
    ReplaceLayer { layer: Layer },
    SetParent { id: String, parent: Option<String> },
    SetLayerFlags { id: String, visible: Option<bool>, locked: Option<bool>, solo: Option<bool> },
    SetTiming { id: String, in_point: f64, out_point: f64 },
    SplitLayer { id: String, at: f64, new_id: String },
    SetBlend { id: String, blend: BlendMode },
    SetBase { layer_id: String, target: PropTarget, value: PropValue },
    SetKeyframe { layer_id: String, target: PropTarget, t: f64, value: PropValue, easing: Option<Easing> },
    RemoveKeyframe { layer_id: String, target: PropTarget, t: f64 },
    MoveKeyframe { layer_id: String, target: PropTarget, from: f64, to: f64 },
    SetKeyEasing { layer_id: String, target: PropTarget, t: f64, easing: Easing },
    AddEffect { layer_id: String, effect: Effect, index: Option<usize> },
    RemoveEffect { layer_id: String, effect_id: String },
    ReorderEffect { layer_id: String, effect_id: String, new_index: usize },
    SetEffectEnabled { layer_id: String, effect_id: String, enabled: bool },
}

impl Command {
    pub fn apply(self, p: &mut Project) -> Result<(), String> {
        use Command::*;
        match self {
            AddLayer { layer, index } => {
                if p.layer(&layer.id).is_some() { return Err(format!("duplicate layer id '{}'", layer.id)); }
                let i = index.unwrap_or(p.layers.len()).min(p.layers.len());
                p.layers.insert(i, layer);
            }
            RemoveLayer { id } => {
                let i = p.index_of(&id)?;
                p.layers.remove(i);
                for l in &mut p.layers {
                    if l.parent.as_deref() == Some(id.as_str()) { l.parent = None; }
                    if let LayerKind::Group { children } = &mut l.kind { children.retain(|c| c != &id); }
                }
            }
            ReorderLayer { id, new_index } => {
                let i = p.index_of(&id)?;
                let l = p.layers.remove(i);
                p.layers.insert(new_index.min(p.layers.len()), l);
            }
            ReplaceLayer { layer } => {
                let id = layer.id.clone();
                *p.layer_mut(&id)? = layer;
            }
            SetParent { id, parent } => {
                if let Some(pid) = &parent {
                    p.index_of(pid)?;
                    if p.is_ancestor_or_self(&id, pid) { return Err("parenting would create a cycle".into()); }
                }
                p.layer_mut(&id)?.parent = parent;
            }
            SetLayerFlags { id, visible, locked, solo } => {
                let l = p.layer_mut(&id)?;
                if let Some(v) = visible { l.visible = v; }
                if let Some(v) = locked { l.locked = v; }
                if let Some(v) = solo { l.solo = v; }
            }
            SetTiming { id, in_point, out_point } => {
                if out_point <= in_point { return Err("out must be > in".into()); }
                let l = p.layer_mut(&id)?;
                l.in_point = in_point;
                l.out_point = out_point;
            }
            SplitLayer { id, at, new_id } => {
                let i = p.index_of(&id)?;
                let src = &p.layers[i];
                if !(src.in_point < at && at < src.out_point) { return Err("split point outside layer".into()); }
                if p.layer(&new_id).is_some() { return Err("duplicate layer id".into()); }
                let mut right = src.clone();
                right.id = new_id;
                right.name = format!("{} (2)", src.name);
                right.in_point = at;
                p.layers[i].out_point = at; // keyframe tetap pada waktu absolut ⇒ animasi kontinu di kedua potongan
                p.layers.insert(i + 1, right);
            }
            SetBlend { id, blend } => { p.layer_mut(&id)?.blend = blend; }
            SetBase { layer_id, target, value } => resolve(p.layer_mut(&layer_id)?, &target)?.set_base(value)?,
            SetKeyframe { layer_id, target, t, value, easing } => {
                resolve(p.layer_mut(&layer_id)?, &target)?.set_key(t, value, easing)?
            }
            RemoveKeyframe { layer_id, target, t } => {
                let mut r = resolve(p.layer_mut(&layer_id)?, &target)?;
                if !with_anim!(&mut r, a => a.remove_key(t)) { return Err("no keyframe at t".into()); }
            }
            MoveKeyframe { layer_id, target, from, to } => {
                let mut r = resolve(p.layer_mut(&layer_id)?, &target)?;
                if !with_anim!(&mut r, a => a.move_key(from, to)) { return Err("no keyframe at t".into()); }
            }
            SetKeyEasing { layer_id, target, t, easing } => {
                let mut r = resolve(p.layer_mut(&layer_id)?, &target)?;
                if !with_anim!(&mut r, a => a.set_easing(t, easing)) { return Err("no keyframe at t".into()); }
            }
            AddEffect { layer_id, effect, index } => {
                let l = p.layer_mut(&layer_id)?;
                if l.effects.iter().any(|e| e.id == effect.id) { return Err("duplicate effect id".into()); }
                let i = index.unwrap_or(l.effects.len()).min(l.effects.len());
                l.effects.insert(i, effect);
            }
            RemoveEffect { layer_id, effect_id } => {
                let l = p.layer_mut(&layer_id)?;
                let n = l.effects.len();
                l.effects.retain(|e| e.id != effect_id);
                if l.effects.len() == n { return Err("effect not found".into()); }
            }
            ReorderEffect { layer_id, effect_id, new_index } => {
                let l = p.layer_mut(&layer_id)?;
                let i = l.effects.iter().position(|e| e.id == effect_id).ok_or("effect not found")?;
                let e = l.effects.remove(i);
                l.effects.insert(new_index.min(l.effects.len()), e);
            }
            SetEffectEnabled { layer_id, effect_id, enabled } => {
                let l = p.layer_mut(&layer_id)?;
                l.effects.iter_mut().find(|e| e.id == effect_id).ok_or("effect not found")?.enabled = enabled;
            }
        }
        Ok(())
    }
}

pub struct Engine {
    project: Arc<Project>,
    undo: Vec<Arc<Project>>,
    redo: Vec<Arc<Project>>,
    last_coalesce: Option<String>,
}

const MAX_UNDO: usize = 200;

impl Engine {
    pub fn new(project: Project) -> Self {
        Self { project: Arc::new(project), undo: vec![], redo: vec![], last_coalesce: None }
    }
    pub fn snapshot(&self) -> Arc<Project> { self.project.clone() }
    pub fn load(&mut self, project: Project) {
        *self = Engine::new(project);
    }

    /// Menerapkan command secara atomik. `coalesce` dengan token sama berturut-turut (mis. satu drag gizmo)
    /// digabung menjadi SATU langkah undo.
    /// Trade-off: clone penuh per command = sederhana & atomik; untuk proyek raksasa ganti ke struktur persisten (`im`)
    /// atau simpan inverse-command.
    pub fn dispatch(&mut self, cmd: Command, coalesce: Option<String>) -> Result<Arc<Project>, String> {
        let before = self.project.clone();
        let mut next = (*before).clone();
        cmd.apply(&mut next)?;
        let merge = coalesce.is_some() && coalesce == self.last_coalesce;
        if !merge {
            self.undo.push(before);
            if self.undo.len() > MAX_UNDO { self.undo.remove(0); }
        }
        self.last_coalesce = coalesce;
        self.redo.clear();
        self.project = Arc::new(next);
        Ok(self.project.clone())
    }
    pub fn undo(&mut self) -> Arc<Project> {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.project, prev));
        }
        self.last_coalesce = None;
        self.project.clone()
    }
    pub fn redo(&mut self) -> Arc<Project> {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.project, next));
        }
        self.last_coalesce = None;
        self.project.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eng() -> Engine {
        let mut p = Project::empty(100, 100, 30.0);
        p.layers.push(Layer::new("a", "A", LayerKind::Null, [50.0, 50.0], 100.0));
        p.layers.push(Layer::new("b", "B", LayerKind::Null, [0.0, 0.0], 100.0));
        Engine::new(p)
    }

    #[test]
    fn parent_cycle_rejected() {
        let mut e = eng();
        e.dispatch(Command::SetParent { id: "b".into(), parent: Some("a".into()) }, None).unwrap();
        assert!(e.dispatch(Command::SetParent { id: "a".into(), parent: Some("b".into()) }, None).is_err());
    }

    #[test]
    fn coalesced_drag_is_one_undo_step() {
        let mut e = eng();
        let tgt = PropTarget::Transform { prop: TransformProp::Position };
        for x in 0..5 {
            e.dispatch(Command::SetBase { layer_id: "a".into(), target: tgt.clone(), value: PropValue::Vec2([x as f32, 0.0]) }, Some("drag".into())).unwrap();
        }
        let p = e.undo();
        assert_eq!(p.layer("a").unwrap().transform.position.base, [50.0, 50.0]);
    }

    #[test]
    fn command_json_contract() {
        let j = r#"{"type":"setKeyframe","layerId":"a","target":{"kind":"transform","prop":"position"},"t":10,"value":[1,2],"easing":{"type":"linear"}}"#;
        let c: Command = serde_json::from_str(j).unwrap();
        let mut p = Project::empty(10, 10, 30.0);
        p.layers.push(Layer::new("a", "A", LayerKind::Null, [0.0, 0.0], 50.0));
        c.apply(&mut p).unwrap();
        assert_eq!(p.layers[0].transform.position.keys.len(), 1);
    }
}
