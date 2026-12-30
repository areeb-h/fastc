//! std/property.c in Rust, step for step, so an input of a seed is the same
//! values here as in a compiled test.
use crate::run::V;

const DEPTH: i64 = 4;
const ELEMENTS: i64 = 5000;
pub const INPUTS: i64 = 100;

#[derive(Default)]
pub struct Gen { state: [u64; 4], left: i64, size: i64, depth: i64, reached: bool, pub seed: u64, pub only: Option<i64>, pub started: Option<i64> }

impl Gen {
    fn next(&mut self) -> u64 {
        let s = &mut self.state;
        let out = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0]; s[3] ^= s[1]; s[1] ^= s[2]; s[0] ^= s[3]; s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        out
    }
    fn begin(&mut self, input: i64, count: i64) {
        let mut x = self.seed ^ (input as u64).wrapping_mul(0xd1b54a32d192ed03);
        for s in &mut self.state {
            x = x.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            *s = z ^ (z >> 31);
        }
        self.size = if count > 1 { (input * 100 / (count - 1)).min(100) } else { 0 };
        (self.depth, self.left, self.reached, self.started) = (0, ELEMENTS, false, Some(input));
    }
    fn draw(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo { return lo; }
        let span = (hi as u64).wrapping_sub(lo as u64);
        if span == u64::MAX { return self.next() as i64; }
        let n = span + 1;
        let limit = u64::MAX - u64::MAX % n;
        loop { let r = self.next(); if r < limit { return (lo as u64).wrapping_add(r % n) as i64; } }
    }
    fn chance(&mut self, n: i64) -> bool { self.draw(0, n - 1) == 0 }
    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        if self.chance(6) {
            let e = [0, 1, -1, lo, hi][self.draw(0, 4) as usize];
            if e >= lo && e <= hi { return e; }
        }
        let bits = 1 + self.size * 62 / 100;
        let bound = if bits >= 63 { i64::MAX } else { (1i64 << bits) - 1 };
        let (a, b) = (lo.max(-bound), hi.min(bound));
        if a > b { self.draw(lo, hi) } else { self.draw(a, b) }
    }
    fn float(&mut self) -> f64 {
        if self.chance(6) { return [0.0, -0.0, 1.0, -1.0, f64::MAX, -f64::MAX, f64::MIN_POSITIVE][self.draw(0, 6) as usize]; }
        let unit = (self.next() >> 11) as f64 * f64::EPSILON / 2.0;
        let mut scale = 1.0;
        for _ in 0..self.size / 10 { scale *= 10.0; }
        (unit * 2.0 - 1.0) * scale
    }
    fn len(&mut self) -> i64 {
        if self.chance(8) { return 0; }
        let deeper = (self.depth - 1).clamp(0, DEPTH);
        let n = self.draw(0, 1 + ((self.size / 5) >> deeper)).min(self.left);
        self.left -= n;
        n
    }
    fn enter(&mut self) -> bool {
        self.depth += 1;
        if self.left <= 0 { return false; }
        self.left -= 1;
        self.depth <= DEPTH
    }
    /// What std.property's function `name` gives, or `None` when there is no such one.
    pub fn call<'a>(&mut self, name: &str, a: &[V<'a>]) -> Option<V<'a>> {
        let i = |k: usize| match a.get(k) { Some(V::Int(n)) => *n, _ => 0 };
        Some(match name.strip_prefix("fastc_property_")? {
            "inputs" => V::Int(INPUTS), "only" => V::Int(self.only.unwrap_or(-1)),
            "begin" => { self.begin(i(0), i(1)); V::Unit }
            "draw" => V::Int(self.draw(i(0), i(1))), "chance" => V::B(self.chance(i(0))), "int" => V::Int(self.int(i(0), i(1))),
            "float" => V::F(self.float()), "len" => V::Int(self.len()),
            "digits" => { let most = 1 + (i(0) - 1) * self.size / 100; V::Int(self.draw(1, most)) }
            "enter" => V::B(self.enter()), "leave" => { self.depth -= 1; V::Unit }
            "variant" => V::Int(if self.depth > DEPTH || self.left <= 0 { i(1) } else { self.draw(0, i(0) - 1) }),
            "complete" => { self.reached = true; V::Unit } "completed" => V::B(self.reached),
            _ => return None,
        })
    }
}
