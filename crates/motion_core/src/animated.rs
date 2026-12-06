use crate::{easing::Easing, math::Lerp};
use serde::{Deserialize, Serialize};

const EPS: f64 = 1e-6; // toleransi kesamaan waktu keyframe (dalam frame)

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Keyframe<T> {
    /// Waktu dalam frame (f64 ⇒ mendukung sub-frame untuk motion blur).
    pub t: f64,
    pub value: T,
    #[serde(default)]
    pub easing: Easing,
}

/// Properti yang bisa dianimasikan. Tanpa keyframe ⇒ nilai konstan `base`.
/// Invarian: `keys` selalu terurut menaik berdasarkan `t` (dijaga oleh `set_key`/`move_key`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Animated<T> {
    pub base: T,
    #[serde(default = "Vec::new")]
    pub keys: Vec<Keyframe<T>>,
}

impl<T: Lerp> Animated<T> {
    pub fn new(base: T) -> Self { Self { base, keys: Vec::new() } }

    /// Evaluasi di waktu `t` (frame). O(log n) lewat binary search.
    pub fn eval(&self, t: f64) -> T {
        let k = &self.keys;
        let (first, last) = match (k.first(), k.last()) {
            (Some(f), Some(l)) => (f, l),
            _ => return self.base,
        };
        if t <= first.t { return first.value; }
        if t >= last.t { return last.value; }
        // i = indeks keyframe terakhir dengan k[i].t <= t  ⇒  segmen [k[i], k[i+1])
        let i = k.partition_point(|kf| kf.t <= t) - 1;
        let (a, b) = (&k[i], &k[i + 1]);
        let p = ((t - a.t) / (b.t - a.t)) as f32;
        T::lerp(a.value, b.value, a.easing.apply(p)) // easing segmen dimiliki keyframe awal
    }

    pub fn set_key(&mut self, t: f64, value: T, easing: Option<Easing>) {
        match self.keys.iter().position(|k| (k.t - t).abs() < EPS) {
            Some(i) => {
                self.keys[i].value = value;
                if let Some(e) = easing { self.keys[i].easing = e; }
            }
            None => {
                let i = self.keys.partition_point(|k| k.t < t);
                self.keys.insert(i, Keyframe { t, value, easing: easing.unwrap_or_default() });
            }
        }
    }
    pub fn remove_key(&mut self, t: f64) -> bool {
        match self.keys.iter().position(|k| (k.t - t).abs() < EPS) {
            Some(i) => { self.keys.remove(i); true }
            None => false,
        }
    }
    /// Memindah keyframe; jika `to` sudah ada keyframe, yang lama ditimpa.
    pub fn move_key(&mut self, from: f64, to: f64) -> bool {
        let Some(i) = self.keys.iter().position(|k| (k.t - from).abs() < EPS) else { return false };
        let mut k = self.keys.remove(i);
        k.t = to;
        self.keys.retain(|o| (o.t - to).abs() >= EPS);
        let j = self.keys.partition_point(|o| o.t < to);
        self.keys.insert(j, k);
        true
    }
    pub fn set_easing(&mut self, t: f64, e: Easing) -> bool {
        match self.keys.iter_mut().find(|k| (k.t - t).abs() < EPS) {
            Some(k) => { k.easing = e; true }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eval_linear_hold_and_clamp() {
        let mut a = Animated::new(0.0f32);
        a.set_key(10.0, 0.0, Some(Easing::Linear));
        a.set_key(20.0, 100.0, Some(Easing::Hold));
        a.set_key(30.0, 0.0, None);
        assert_eq!(a.eval(0.0), 0.0);
        assert!((a.eval(15.0) - 50.0).abs() < 1e-4);
        assert_eq!(a.eval(25.0), 100.0); // hold
        assert_eq!(a.eval(99.0), 0.0);
    }
}
