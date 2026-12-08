//! Standalone A1 reference model; not linked into the production runtime.
//! Run: rustc --edition=2021 --test experiments/morphmap/tiny_index.rs -o /tmp/morphmap-test && /tmp/morphmap-test
use std::collections::HashMap;
use std::hash::Hash;

struct Map<K, V, const N: usize> {
    entries: Vec<Option<(K, V)>>,
    index: Option<HashMap<K, usize>>,
    len: usize,
}

impl<K: Eq + Hash + Clone, V, const N: usize> Map<K, V, N> {
    fn new() -> Self {
        Self { entries: Vec::new(), index: None, len: 0 }
    }
    fn locate(&self, key: &K) -> Option<usize> {
        if let Some(index) = &self.index {
            return index.get(key).copied();
        }
        self.entries.iter().position(|e| e.as_ref().is_some_and(|(k, _)| k == key))
    }
    fn get(&self, key: &K) -> Option<&V> {
        self.locate(key).and_then(|i| self.entries[i].as_ref().map(|(_, v)| v))
    }
    fn insert(&mut self, key: K, value: V) {
        if let Some(i) = self.locate(&key) {
            self.entries[i].as_mut().unwrap().1 = value;
            return;
        }
        if self.index.is_none() && self.len >= N {
            self.index = Some(self.entries.iter().enumerate().filter_map(
                |(i, e)| e.as_ref().map(|(k, _)| (k.clone(), i))
            ).collect());
        }
        if let Some(index) = &mut self.index {
            index.insert(key.clone(), self.entries.len());
        }
        self.entries.push(Some((key, value)));
        self.len += 1;
    }
    fn remove(&mut self, key: &K) -> Option<V> {
        let i = self.locate(key)?;
        let (_, value) = self.entries[i].take().unwrap();
        self.len -= 1;
        if let Some(index) = &mut self.index { index.remove(key); }
        // Bound tiny scans even under deletion churn; compact large maps
        // when at least half of the physical entries are dead.
        if self.index.is_none() || self.len <= self.entries.len() / 2 {
            self.entries.retain(Option::is_some);
            if let Some(index) = &mut self.index {
                index.clear();
                for (i, e) in self.entries.iter().enumerate() {
                    index.insert(e.as_ref().unwrap().0.clone(), i);
                }
            }
        }
        Some(value)
    }
    fn pairs(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().filter_map(|e| e.as_ref().map(|(k,v)| (k,v)))
    }
}

#[test]
fn promotion_and_order() {
    let mut m = Map::<i64, i64, 4>::new();
    for i in 0..4 { m.insert(i, i); }
    assert!(m.index.is_none());
    m.insert(1, 99);
    assert!(m.index.is_none());
    m.insert(4, 4);
    assert!(m.index.is_some());
    assert_eq!(m.remove(&1), Some(99));
    m.insert(1, 7);
    assert_eq!(m.pairs().map(|(k,_)| *k).collect::<Vec<_>>(), vec![0,2,3,4,1]);
}

#[test]
fn differential_churn() {
    let mut m = Map::<i64, i64, 8>::new();
    let mut reference = Vec::<(i64,i64)>::new();
    let mut state = 123456789u64;
    for step in 0..20000i64 {
        state ^= state << 13; state ^= state >> 7; state ^= state << 17;
        let key = (state % 97) as i64 - 48;
        let pos = reference.iter().position(|(k,_)| *k == key);
        if state & 3 == 0 {
            assert_eq!(m.remove(&key), pos.map(|i| reference.remove(i).1));
        } else {
            m.insert(key, step);
            if let Some(i) = pos { reference[i].1 = step; }
            else { reference.push((key,step)); }
        }
        assert_eq!(m.get(&key).copied(), reference.iter().find(|(k,_)| *k == key).map(|(_,v)| *v));
        assert_eq!(m.pairs().map(|(k,v)| (*k,*v)).collect::<Vec<_>>(), reference);
        assert_eq!(m.len, reference.len());
    }
}

#[test]
fn tiny_churn_stays_bounded() {
    let mut m = Map::<i64,i64,4>::new();
    for i in 0..1000 {
        m.insert(i,i);
        assert_eq!(m.remove(&i), Some(i));
        assert!(m.entries.is_empty());
        assert!(m.index.is_none());
    }
}
