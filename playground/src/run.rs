//! Runs a checked program without compiling it, for the website's editor.
//! What it doesn't know it refuses, never guesses.
use crate::generate::Gen;
use fastc_check::hir::*;
use std::{cmp::Ordering, collections::HashMap, fmt::Write, rc::Rc};

#[derive(Clone)]
pub enum V<'a> {
    Unit, Int(i64), Dec(i128, u32), F(f64), B(bool), S(Rc<String>), A(Rc<Vec<V<'a>>>), M(Rc<MapV<'a>>),
    /// A record, or a sum type's variant (`tag`).
    R(usize, usize, Rc<Vec<V<'a>>>), T(Rc<Vec<V<'a>>>), O(Option<Rc<V<'a>>>), Fn(Rc<(Vec<V<'a>>, &'a HLambda)>),
}
#[derive(Clone, Default)]
pub struct MapV<'a> { items: Vec<(V<'a>, V<'a>)>, at: HashMap<String, usize> }
pub enum Flow<'a> { Return(V<'a>), Break, Continue, Raise(V<'a>), Prop(V<'a>), Panic(String), Stop(String) }
type R<'a, T> = Result<T, Flow<'a>>;
enum St<'a> { F(usize), I(i64, bool), K(V<'a>) }

pub struct Run<'a> { pub p: &'a HProgram, pub out: String, pub fuel: u64, pub line: usize, depth: u32, scratch: Vec<V<'a>>, pub gen_: Gen, pub err: String }

/// The most text one value may hold, and the most items one list may, on the
/// page: doubling either must end before the tab's memory does.
const TEXT: usize = 1 << 20;
const ITEMS: usize = 2_000_000;
/// The most output the page shows, and the most of a panic or a test's input.
const OUTPUT: usize = 200_000;
pub const MESSAGE: usize = 4_000;
/// `t`, cut to at most `most` bytes, with a mark when it was longer.
pub fn short(mut t: String, most: usize) -> String {
    if t.len() > most { let mut at = most; while !t.is_char_boundary(at) { at -= 1; } t.truncate(at); t.push('…'); }
    t
}

fn stop<'a, T>(what: impl Into<String>) -> R<'a, T> { Err(Flow::Stop(what.into())) }
fn panic<'a, T>(what: impl Into<String>) -> R<'a, T> { Err(Flow::Panic(what.into())) }
fn s<'a>(t: impl Into<String>) -> V<'a> { V::S(Rc::new(t.into())) }
fn arr<'a>(v: Vec<V<'a>>) -> V<'a> { V::A(Rc::new(v)) }
fn opt<'a>(v: Option<V<'a>>) -> V<'a> { V::O(v.map(Rc::new)) }
fn pow(n: u32) -> Option<i128> { 10i128.checked_pow(n) }
fn scale(t: &Ty) -> u32 { match t { Ty::Decimal(d) => d.scale, Ty::Opt(t) => scale(t), _ => 0 } }
fn dec_of(t: &Ty) -> Option<Dec> { match t { Ty::Decimal(d) => Some(*d), Ty::Opt(t) => dec_of(t), _ => None } }
fn dec_text(x: i128, scale: u32) -> String {
    let mut d = x.unsigned_abs().to_string();
    if scale > 0 { while d.len() <= scale as usize { d.insert(0, '0'); } let at = d.len() - scale as usize; d.insert(at, '.'); }
    if x < 0 { d.insert(0, '-'); }
    d
}
fn float_text(x: f64, prec: Option<u32>) -> String {
    if x.is_nan() { return "nan".into(); }
    if x.is_infinite() { return if x < 0.0 { "-inf" } else { "inf" }.into(); }
    if let Some(p) = prec { return format!("{x:.*}", p as usize); }
    let t = format!("{:e}", x.abs());
    let (m, e) = t.split_once('e').unwrap();
    let (e, d): (i32, String) = (e.parse().unwrap(), m.chars().filter(|c| *c != '.').collect());
    let mut o = String::from(if x.is_sign_negative() { "-" } else { "" });
    if (-4..16).contains(&e) {
        if e >= 0 {
            let e = e as usize;
            for i in 0..=e { o.push(d.as_bytes().get(i).map_or('0', |b| *b as char)); }
            o.push('.');
            o.push_str(d.get(e + 1..).filter(|r| !r.is_empty()).unwrap_or("0"));
        } else { o.push_str("0."); for _ in 0..-e - 1 { o.push('0'); } o.push_str(&d); }
    } else {
        o.push_str(&d[..1]);
        if d.len() > 1 { o.push('.'); o.push_str(&d[1..]); }
        let _ = write!(o, "e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs());
    }
    o
}
fn divide(a: i128, b: i128, e: i64, mode: Rounding) -> Option<i128> {
    let (mut n, mut d) = (a, b);
    if e >= 0 { n = n.checked_mul(pow(e as u32)?)?; } else { d = d.checked_mul(pow(-e as u32)?)?; }
    let neg = (n < 0) != (d < 0);
    let (n, d) = (n.unsigned_abs(), d.unsigned_abs());
    let (mut q, r) = (n / d, n % d);
    if r != 0 {
        let half = r.cmp(&(d - r));
        let up = match mode {
            Rounding::Up => true, Rounding::Down => false, Rounding::Ceiling => !neg, Rounding::Floor => neg,
            Rounding::HalfUp => half != Ordering::Less, Rounding::HalfDown => half == Ordering::Greater,
            Rounding::HalfEven => half == Ordering::Greater || half == Ordering::Equal && q & 1 == 1,
        };
        if up { q += 1; }
    }
    let q = i128::try_from(q).ok()?;
    Some(if neg { -q } else { q })
}
fn fit(x: i128, from: u32, to: Dec) -> Option<i128> {
    let v = if from > to.scale { let p = pow(from - to.scale)?; if x % p != 0 { return None; } x / p } else { x.checked_mul(pow(to.scale - from)?)? };
    (v.unsigned_abs() < pow(to.digits)? as u128).then_some(v)
}
fn read_dec(t: &str, to: Dec) -> Option<i128> {
    let (neg, t) = match t.as_bytes().first()? { b'-' => (true, &t[1..]), b'+' => (false, &t[1..]), _ => (false, t) };
    let (w, f) = match t.split_once('.') { Some((w, f)) if !f.is_empty() => (w, f), Some(_) => return None, None => (t, "") };
    if w.is_empty() || !w.bytes().chain(f.bytes()).all(|b| b.is_ascii_digit()) { return None; }
    let f = f.trim_end_matches('0');
    if f.len() > to.scale as usize { return None; }
    let all = format!("{w}{f:0<n$}", n = to.scale as usize);
    let all = all.trim_start_matches('0');
    if all.len() > to.digits as usize { return None; }
    let v: i128 = if all.is_empty() { 0 } else { all.parse().ok()? };
    Some(if neg { -v } else { v })
}
fn float_ok(t: &str) -> bool {
    let t = t.strip_prefix(['+', '-']).unwrap_or(t);
    let (m, e) = match t.split_once(['e', 'E']) { Some((m, e)) => (m, Some(e.strip_prefix(['+', '-']).unwrap_or(e))), None => (t, None) };
    let digits = |d: &str| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit());
    let m = match m.split_once('.') { Some((a, b)) => digits(a) && digits(b), None => digits(m) };
    m && e.is_none_or(digits)
}
fn space(c: char) -> bool { matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c') }

impl<'a> V<'a> {
    fn int(&self) -> i64 { match self { V::Int(i) => *i, _ => 0 } }
    fn str(&self) -> &str { match self { V::S(s) => s, _ => "" } }
    fn list(&self) -> &[V<'a>] { match self { V::A(a) | V::T(a) | V::R(_, _, a) => a, _ => &[] } }
    fn same(&self, o: &V<'a>) -> bool {
        match (self, o) {
            (V::A(a), V::A(b)) | (V::T(a), V::T(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| a.same(b)),
            (V::R(i, t, a), V::R(j, u, b)) => i == j && t == u && a.iter().zip(b.iter()).all(|(a, b)| a.same(b)),
            (V::O(a), V::O(b)) => match (a, b) { (Some(a), Some(b)) => a.same(b), (None, None) => true, _ => false },
            (V::M(a), V::M(b)) => a.items.len() == b.items.len() && a.items.iter().all(|(k, v)| b.at.get(&key(k)).is_some_and(|i| b.items[*i].1.same(v))),
            (V::Unit, V::Unit) => true,
            (V::F(a), V::F(b)) => a == b,
            (V::B(a), V::B(b)) => a == b,
            _ => self.order(o) == Some(Ordering::Equal),
        }
    }
    fn order(&self, o: &V<'a>) -> Option<Ordering> {
        match (self, o) {
            (V::Int(a), V::Int(b)) => Some(a.cmp(b)),
            (V::Dec(a, _), V::Dec(b, _)) => Some(a.cmp(b)),
            (V::F(a), V::F(b)) => a.partial_cmp(b),
            (V::S(a), V::S(b)) => Some(a.as_bytes().cmp(b.as_bytes())),
            (V::T(a), V::T(b)) | (V::R(_, _, a), V::R(_, _, b)) => {
                for (a, b) in a.iter().zip(b.iter()) { let c = a.order(b)?; if c != Ordering::Equal { return Some(c); } }
                Some(Ordering::Equal)
            }
            _ => None,
        }
    }
}
fn key(v: &V) -> String {
    match v {
        V::Int(i) => i.to_string(), V::S(s) => format!("\"{s}"), V::B(b) => b.to_string(), V::Dec(d, _) => d.to_string(),
        V::T(a) | V::A(a) => a.iter().map(|x| { let k = key(x); format!("{}:{k}", k.len()) }).collect(),
        V::R(i, t, a) => format!("{i}.{t}({})", a.iter().map(|x| { let k = key(x); format!("{}:{k}", k.len()) }).collect::<String>()),
        V::O(o) => o.as_ref().map_or("-".into(), |v| format!("+{}", key(v))), _ => "?".into(),
    }
}
impl<'a> MapV<'a> {
    fn set(&mut self, k: V<'a>, v: V<'a>) {
        let id = key(&k);
        match self.at.get(&id) { Some(i) => self.items[*i].1 = v, None => { self.at.insert(id, self.items.len()); self.items.push((k, v)); } }
    }
    fn get(&self, k: &V<'a>) -> Option<&V<'a>> { self.at.get(&key(k)).map(|i| &self.items[*i].1) }
    fn remove(&mut self, k: &V<'a>) -> Option<V<'a>> {
        let i = self.at.remove(&key(k))?;
        let v = self.items.remove(i).1;
        for n in self.at.values_mut() { if *n > i { *n -= 1; } }
        Some(v)
    }
}

impl<'a> Run<'a> {
    pub fn new(p: &'a HProgram) -> Self { Run { p, out: String::new(), fuel: 20_000_000, line: 0, depth: 0, scratch: Vec::new(), gen_: Gen::default(), err: String::new() } }

    pub fn show(&self, v: &V<'a>, prec: Option<u32>, repr: bool, o: &mut String) {
        // Whoever asked refuses a text this long; writing more of it is a waste.
        if o.len() > TEXT { return; }
        let many = |a: &[V<'a>], o: &mut String| for (i, x) in a.iter().enumerate() { if i > 0 { o.push_str(", "); } self.show(x, prec, true, o); };
        match v {
            V::Unit => {}
            V::Int(i) => { let _ = write!(o, "{i}"); }
            V::Dec(x, n) => o.push_str(&dec_text(*x, *n)),
            V::F(x) => o.push_str(&float_text(*x, prec)),
            V::B(b) => o.push_str(if *b { "true" } else { "false" }),
            V::S(t) if !repr => o.push_str(t),
            V::S(t) => { o.push('"'); for c in t.chars() { match c { '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"), '\n' => o.push_str("\\n"), '\t' => o.push_str("\\t"), c => o.push(c) } } o.push('"'); }
            V::A(a) => { o.push('['); many(a, o); o.push(']'); }
            V::T(a) => { o.push('('); many(a, o); o.push(')'); }
            V::M(m) => { o.push('{'); for (i, (k, v)) in m.items.iter().enumerate() { if i > 0 { o.push_str(", "); } self.show(k, prec, true, o); o.push_str(": "); self.show(v, prec, true, o); } o.push('}'); }
            V::O(None) => o.push_str("none"),
            V::O(Some(v)) => self.show(v, prec, repr, o),
            V::Fn(_) => o.push_str("fn"),
            V::R(id, tag, a) => {
                let t = &self.p.types[*id];
                if t.opaque { o.push_str(&t.name); if !t.sum { o.push_str("(…)"); } return; }
                let w = &t.variants[*tag];
                o.push_str(if t.sum { &w.name } else { &t.name });
                if a.is_empty() { return; }
                o.push('(');
                for (i, x) in a.iter().enumerate() { if i > 0 { o.push_str(", "); } o.push_str(&w.fields[i].0); o.push_str(": "); self.show(x, prec, true, o); }
                o.push(')');
            }
        }
    }
    fn hole(&self, v: &V<'a>, spec: Option<&fastc_syntax::ast::FmtSpec>, o: &mut String) {
        let Some(f) = spec else { return self.show(v, None, false, o) };
        let mut t = String::new();
        self.show(v, f.prec, false, &mut t);
        let pad = (f.width.unwrap_or(0) as usize).saturating_sub(t.chars().count());
        let number = matches!(v, V::Int(_) | V::F(_) | V::Dec(..));
        match f.align.unwrap_or(if number { '>' } else { '<' }) {
            '0' if t.trim_start_matches('-').starts_with(|c: char| c.is_ascii_digit()) => { let at = usize::from(t.starts_with('-')); t.insert_str(at, &"0".repeat(pad)); }
            '0' | '>' => t.insert_str(0, &" ".repeat(pad)),
            '^' => { t.insert_str(0, &" ".repeat(pad / 2)); t.push_str(&" ".repeat(pad - pad / 2)); }
            _ => t.push_str(&" ".repeat(pad)),
        }
        o.push_str(&t);
    }
    pub fn call(&mut self, g: usize, args: Vec<V<'a>>) -> R<'a, (V<'a>, Vec<V<'a>>)> {
        let f = &self.p.fns[g];
        self.depth += 1;
        if self.depth > 250 { return stop("a function that calls itself this deeply"); }
        let mut fr = vec![V::Unit; f.locals.len()];
        for (p, a) in f.params.iter().zip(args) { fr[*p] = a; }
        let line = self.line;
        let r = self.block(&f.body, &mut fr);
        self.depth -= 1;
        let v = match r { Ok(()) => V::Unit, Err(Flow::Return(v)) => v, Err(Flow::Prop(v)) => return Err(Flow::Raise(v)), Err(e) => return Err(e) };
        self.line = line;
        Ok((v, fr))
    }
    fn block(&mut self, b: &'a HBlock, fr: &mut Vec<V<'a>>) -> R<'a, ()> { for x in &b.stmts { self.stmt(x, fr)?; } Ok(()) }
    fn tick(&mut self) -> R<'a, ()> { if self.fuel == 0 { return stop("a program that runs this long"); } self.fuel -= 1; Ok(()) }
    fn turn(&mut self, body: &'a HBlock, fr: &mut Vec<V<'a>>) -> R<'a, bool> {
        self.tick()?;
        match self.block(body, fr) { Ok(()) | Err(Flow::Continue) => Ok(true), Err(Flow::Break) => Ok(false), Err(e) => Err(e) }
    }
    fn stmt(&mut self, x: &'a HStmt, fr: &mut Vec<V<'a>>) -> R<'a, ()> {
        self.tick()?;
        if x.line > 0 { self.line = x.line; }
        match &x.kind {
            HStmtKind::Let { local, value } | HStmtKind::Assign { local, value } => { let v = self.expr(value, fr)?; fr[*local] = v; }
            HStmtKind::Compound { local, op, value } => { let b = self.expr(value, fr)?; let a = fr[*local].clone(); fr[*local] = self.arith(*op, a, b, None)?; }
            HStmtKind::PlaceSet { place, value } => { let st = self.steps(place, fr)?; let v = self.expr(value, fr)?; self.at(place, &st, fr, Some(V::Unit)).map(|p| *p = v)?; }
            HStmtKind::PlaceCompound { place, op, value } => {
                let st = self.steps(place, fr)?;
                let b = self.expr(value, fr)?;
                let a = self.at(place, &st, fr, None)?.clone();
                let v = self.arith(*op, a, b, None)?;
                *self.at(place, &st, fr, None)? = v;
            }
            HStmtKind::Expr(e) => { self.expr(e, fr)?; }
            HStmtKind::If { cond, then, els } => if self.truth(cond, fr)? { self.block(then, fr)? } else if let Some(b) = els { self.block(b, fr)? },
            HStmtKind::IfLet { local, value, then, els } => match self.expr(value, fr)? {
                V::O(Some(v)) => { fr[*local] = (*v).clone(); self.block(then, fr)? }
                _ => if let Some(b) = els { self.block(b, fr)? },
            },
            HStmtKind::While { cond, body } => while self.truth(cond, fr)? { if !self.turn(body, fr)? { break; } },
            HStmtKind::ForRange { var, start, end, inclusive, body } => {
                let (a, b) = (self.expr(start, fr)?.int(), self.expr(end, fr)?.int());
                let mut i = a;
                while i < b || *inclusive && i == b {
                    if let Some(v) = var { fr[*v] = V::Int(i); }
                    if !self.turn(body, fr)? || i == b { break; }
                    i += 1;
                }
            }
            HStmtKind::ForArray { var, arr, body } => {
                let V::A(a) = self.expr(arr, fr)? else { return stop("this kind of loop") };
                for x in a.iter() { if let Some(v) = var { fr[*v] = x.clone(); } if !self.turn(body, fr)? { break; } }
            }
            HStmtKind::Return(v) => { let v = match v { Some(e) => self.expr(e, fr)?, None => V::Unit }; return Err(Flow::Return(v)); }
            HStmtKind::Raise(e) => { let v = self.expr(e, fr)?; return Err(Flow::Prop(v)); }
            HStmtKind::Seq(xs) => for x in xs { self.stmt(x, fr)?; },
            HStmtKind::Break => return Err(Flow::Break),
            HStmtKind::Continue => return Err(Flow::Continue),
            HStmtKind::Region { body, .. } => self.block(body, fr)?,
        }
        Ok(())
    }
    fn truth(&mut self, e: &'a HExpr, fr: &mut Vec<V<'a>>) -> R<'a, bool> { Ok(matches!(self.expr(e, fr)?, V::B(true))) }
    fn steps(&mut self, p: &'a Place, fr: &mut Vec<V<'a>>) -> R<'a, Vec<St<'a>>> {
        p.path.iter().map(|x| Ok(match x { Step::Field(i) => St::F(*i), Step::Index { index, from_end } => St::I(self.expr(index, fr)?.int(), *from_end), Step::Key(k) => St::K(self.expr(k, fr)?) })).collect()
    }
    /// The place itself; a missing last key is added when `add` is given.
    fn at<'f>(&self, p: &Place, st: &[St<'a>], fr: &'f mut [V<'a>], add: Option<V<'a>>) -> R<'a, &'f mut V<'a>> {
        let mut v = &mut fr[p.local];
        for (n, x) in st.iter().enumerate() {
            v = match (x, v) {
                (St::F(i), V::R(_, _, a) | V::T(a)) => &mut Rc::make_mut(a)[*i],
                (St::I(i, end), V::A(a)) => { let i = index(*i, *end, a.len())?; &mut Rc::make_mut(a)[i] }
                (St::K(k), V::M(m)) => {
                    let m = Rc::make_mut(m);
                    if m.get(k).is_none() {
                        match &add { Some(z) if n + 1 == st.len() => m.set(k.clone(), z.clone()), _ => { let mut t = String::new(); self.show(k, None, true, &mut t); return panic(format!("key {t} is not in the map")); } }
                    }
                    let i = m.at[&key(k)];
                    &mut m.items[i].1
                }
                _ => return stop("this kind of change"),
            };
        }
        Ok(v)
    }
    fn arith(&self, op: Arith, a: V<'a>, b: V<'a>, ty: Option<&Ty>) -> R<'a, V<'a>> {
        use Arith::*;
        if let (V::F(a), V::F(b)) = (&a, &b) { return Ok(V::F(match op { FloatAdd => a + b, FloatSub => a - b, FloatMul => a * b, FloatDiv => a / b, _ => return stop("this calculation") })); }
        let (x, y) = match (&a, &b) { (V::Int(x), V::Int(y)) => (*x, *y), _ => return stop("this calculation") };
        let fixed = match ty { Some(Ty::Fixed(f)) => Some(*f), Some(_) => None, None => None };
        if fixed == Some(Fixed::U64) { return stop("u64 calculations"); }
        let over = |sign: &str| { let kind = fixed.map_or(String::new(), |f| format!(" ({})", f.name())); panic(format!("integer overflow: {x} {sign} {y}{kind}")) };
        let ok = |r: Option<i64>, sign: &str| match r { Some(v) if fixed.is_none_or(|f| f.holds(v as i128)) => Ok(V::Int(v)), _ => over(sign) };
        match op {
            IntAdd => ok(x.checked_add(y), "+"), IntSub => ok(x.checked_sub(y), "-"), IntMul => ok(x.checked_mul(y), "*"),
            IntDivFloat => Ok(V::F(x as f64 / y as f64)),
            IntDiv if y == 0 => panic("integer division by zero"), IntDiv => ok(x.checked_div_euclid(y), "//"),
            IntMod if y == 0 => panic("integer remainder by zero"), IntMod => Ok(V::Int(x.checked_rem_euclid(y).unwrap_or(0))),
            BitAnd => Ok(V::Int(x & y)), BitOr => Ok(V::Int(x | y)), BitXor => Ok(V::Int(x ^ y)),
            Shl | Shr => {
                let bits = fixed.map_or(64, |f| f.bits());
                if y < 0 || y >= bits as i64 { return panic(format!("shift by {y} is out of range for {} (0 to {})", fixed.map_or("int", |f| f.name()), bits - 1)); }
                if op == Shr { return Ok(V::Int(x >> y)); }
                let v = x.wrapping_shl(y as u32);
                Ok(V::Int(fixed.map_or(v, |f| wrap(v, f))))
            }
            _ => stop("this calculation"),
        }
    }
    fn args(&mut self, xs: &'a [HExpr], fr: &mut Vec<V<'a>>) -> R<'a, Vec<V<'a>>> { xs.iter().map(|x| self.expr(x, fr)).collect() }
    fn apply(&mut self, f: V<'a>, args: Vec<V<'a>>) -> R<'a, V<'a>> {
        let V::Fn(f) = f else { return stop("this function value") };
        self.depth += 1;
        if self.depth > 250 { return stop("a function that calls itself this deeply"); }
        let mut fr = f.0.clone();
        for (p, a) in f.1.params.iter().zip(args) { fr[*p] = a; }
        let r = self.expr(&f.1.body, &mut fr);
        self.depth -= 1;
        match r { Err(Flow::Prop(v)) => Err(Flow::Raise(v)), Err(Flow::Return(v)) => Ok(v), r => r }
    }
    fn pieces(&mut self, ps: &'a [HPiece], fr: &mut Vec<V<'a>>) -> R<'a, String> {
        let mut o = String::new();
        for p in ps { match p { HPiece::Lit(t) => o.push_str(t), HPiece::Hole(e, f) => { let v = self.expr(e, fr)?; self.hole(&v, f.as_ref(), &mut o); } } if o.len() > TEXT { return stop("text this long"); } }
        Ok(o)
    }
    fn pat(&self, p: &'a HPat, v: &V<'a>, ty: Option<&'a Ty>, fr: &mut Vec<V<'a>>) -> bool {
        match (p, v) {
            (HPat::Wild, _) => true,
            (HPat::Bind(l), _) => { fr[*l] = v.clone(); true }
            (HPat::Int(n), V::Int(i)) => n == i,
            (HPat::Range { lo, hi, inclusive }, V::Int(i)) => i >= lo && (i < hi || *inclusive && i == hi),
            (HPat::Bool(a), V::B(b)) => a == b,
            (HPat::Str(a), V::S(b)) => a == &**b,
            (HPat::Variant { tag, fields }, V::R(id, t, a)) => tag == t && fields.iter().all(|(i, p)| self.pat(p, &a[*i], self.p.types[*id].variants[*t].fields.get(*i).map(|f| &f.1), fr)),
            (HPat::Variant { fields, .. }, V::T(a)) => fields.iter().all(|(i, p)| self.pat(p, &a[*i], match ty { Some(Ty::Tuple(ts)) => ts.get(*i), _ => None }, fr)),
            (HPat::Or(ps), _) => ps.iter().any(|p| self.pat(p, v, ty, fr)),
            (HPat::None, V::O(o)) => o.is_none(),
            (HPat::Some(p), V::O(Some(x))) => self.pat(p, x, match ty { Some(Ty::Opt(t)) => Some(t), _ => None }, fr),
            (HPat::Member(i, p), _) => { let Some(Ty::Errs(ts)) = ty else { return false }; matches!((&ts[*i], v), (Ty::Record(r) | Ty::Sum(r), V::R(id, ..)) if r.id == *id) && self.pat(p, v, ts.get(*i), fr) }
            _ => false,
        }
    }
    fn expr(&mut self, e: &'a HExpr, fr: &mut Vec<V<'a>>) -> R<'a, V<'a>> {
        use HExprKind as H;
        Ok(match &e.kind {
            H::Int(i) if *i < 0 && matches!(e.ty, Ty::Fixed(Fixed::U64)) => return stop("u64"), H::Int(i) => V::Int(*i), H::Decimal(d) => V::Dec(*d, scale(&e.ty)), H::Float(f) => V::F(*f), H::Bool(b) => V::B(*b), H::Str(t) => s(&**t),
            H::Interp(ps) => s(self.pieces(ps, fr)?),
            H::Local(l) => fr[*l].clone(),
            H::Array(xs) => arr(self.args(xs, fr)?), H::Tuple(xs) => V::T(Rc::new(self.args(xs, fr)?)),
            H::Map(xs) => { let mut m = MapV::default(); for (k, v) in xs { let k = self.expr(k, fr)?; let v = self.expr(v, fr)?; m.set(k, v); } V::M(Rc::new(m)) }
            H::IntNeg(x) => { let v = self.expr(x, fr)?.int(); match v.checked_neg() { Some(n) if !matches!(&e.ty, Ty::Fixed(f) if !f.holds(n as i128)) => V::Int(n), _ => return panic(format!("integer overflow: -({v})")) } }
            H::FloatNeg(x) => match self.expr(x, fr)? { V::F(f) => V::F(-f), _ => return stop("this calculation") },
            H::BitNot(x) => { let v = !self.expr(x, fr)?.int(); V::Int(if let Ty::Fixed(f) = &e.ty { wrap(v, *f) } else { v }) }
            H::Not(x) => V::B(!self.truth(x, fr)?),
            H::Arith(op, a, b) => { let a = self.expr(a, fr)?; let b = self.expr(b, fr)?; self.arith(*op, a, b, Some(&e.ty))? }
            H::Cmp(op, a, b) => {
                if matches!(a.ty, Ty::Fixed(Fixed::U64)) { return stop("u64 comparisons"); }
                let (a, b) = (self.expr(a, fr)?, self.expr(b, fr)?);
                use fastc_check::hir::Cmp as C;
                V::B(match op { C::Eq => a.same(&b), C::Ne => !a.same(&b), _ => {
                    let Some(o) = a.order(&b) else { return if nan(&a) || nan(&b) { panic("ordering comparison with NaN") } else { stop("this comparison") } };
                    match op { C::Lt => o.is_lt(), C::Le => o.is_le(), C::Gt => o.is_gt(), _ => o.is_ge() }
                } })
            }
            H::And(a, b) => V::B(self.truth(a, fr)? && self.truth(b, fr)?), H::Or(a, b) => V::B(self.truth(a, fr)? || self.truth(b, fr)?),
            H::Call(g, xs) => {
                let args = self.args(xs, fr)?;
                let (v, back) = self.call(*g, args)?;
                for (i, l) in mut_args(self.p, *g, xs) { fr[l] = back[self.p.fns[*g].params[i]].clone(); }
                v
            }
            H::ExternCall(x, xs) => {
                let name = self.p.externs[*x].name.clone();
                let a = self.args(xs, fr)?;
                if let Some(v) = self.gen_.call(&name, &a) { return Ok(v); }
                let f = |i: usize| match a.get(i) { Some(V::F(x)) => *x, _ => f64::NAN };
                match name.as_str() { "fastc_log_request_route" => V::Unit, "fastc_log_request_id" => arr(Vec::new()), "pow" => V::F(f(0).powf(f(1))), _ => return stop(format!("`{name}`, which calls C")) }
            }
            H::Lambda(l) | H::MakeFn(l, _) => V::Fn(Rc::new((fr.clone(), l))),
            H::CallParam(l, xs) => { let a = self.args(xs, fr)?; self.apply(fr[*l].clone(), a)? }
            H::CallFn(f, xs) => { let f = self.expr(f, fr)?; let a = self.args(xs, fr)?; self.apply(f, a)? }
            H::Inline { binds, body, .. } => { for (l, x) in binds { let v = self.expr(x, fr)?; fr[*l] = v; } self.expr(body, fr)? }
            H::Each { op, arr: a, init, lambda } => self.each(*op, a, init.as_deref(), lambda, fr)?,
            H::Builtin(b, xs) => self.builtin(*b, xs, &e.ty, fr)?,
            H::Push(p, x) => {
                let st = self.steps(p, fr)?; let v = self.expr(x, fr)?;
                match (self.at(p, &st, fr, None)?, v) { (V::A(a), v) => Rc::make_mut(a).push(v), (V::S(a), V::S(b)) => { if a.len() > TEXT { return stop("text this long"); } Rc::make_mut(a).push_str(&b) } _ => return stop("this kind of change") }
                V::Unit
            }
            H::Append(p, x) => { let st = self.steps(p, fr)?; let v = self.expr(x, fr)?; let V::A(a) = self.at(p, &st, fr, None)? else { return stop("this kind of change") }; if a.len() + v.list().len() > ITEMS { return stop("a list this long"); } Rc::make_mut(a).extend(v.list().iter().cloned()); V::Unit }
            H::Pop(p) => { let st = self.steps(p, fr)?; let V::A(a) = self.at(p, &st, fr, None)? else { return stop("this kind of change") }; opt(Rc::make_mut(a).pop()) }
            H::Truncate(p, n) => { let st = self.steps(p, fr)?; let n = self.expr(n, fr)?.int(); if n < 0 { return panic(format!("truncate() to a negative count")); } let V::A(a) = self.at(p, &st, fr, None)? else { return stop("this kind of change") }; Rc::make_mut(a).truncate(n as usize); V::Unit }
            H::Sort(p, range) => {
                let st = self.steps(p, fr)?;
                let r = match range { Some(r) => Some((self.expr(&r[0], fr)?.int(), self.expr(&r[1], fr)?.int())), None => None };
                let V::A(a) = self.at(p, &st, fr, None)? else { return stop("this kind of change") };
                let n = a.len();
                let (lo, hi) = r.unwrap_or((0, n as i64));
                if lo < 0 || hi < lo || hi as usize > n { return panic(format!("sort({lo}..{hi}) out of bounds (count {n})")); }
                Rc::make_mut(a)[lo as usize..hi as usize].sort_by(|a, b| a.order(b).unwrap_or(Ordering::Equal));
                V::Unit
            }
            H::Remove(p, k) => { let st = self.steps(p, fr)?; let k = self.expr(k, fr)?; let V::M(m) = self.at(p, &st, fr, None)? else { return stop("this kind of change") }; opt(Rc::make_mut(m).remove(&k)) }
            H::Record { spread, fields } => {
                let Ty::Record(t) = &e.ty else { return stop("this record") };
                let mut all = match spread { Some(x) => self.expr(x, fr)?.list().to_vec(), None => vec![V::Unit; self.p.types[t.id].variants[0].fields.len()] };
                for (i, x) in fields { all[*i] = self.expr(x, fr)?; }
                V::R(t.id, 0, Rc::new(all))
            }
            H::Variant { tag, fields } => {
                let (Ty::Sum(t) | Ty::Record(t)) = &e.ty else { return stop("this value") };
                let mut all = vec![V::Unit; fields.len()];
                for (i, x) in fields { let v = self.expr(x, fr)?; if *i >= all.len() { all.resize(*i + 1, V::Unit); } all[*i] = v; }
                V::R(t.id, *tag, Rc::new(all))
            }
            H::Match { scrut, arms } => {
                let v = self.expr(scrut, fr)?;
                for a in arms {
                    if !self.pat(&a.pat, &v, Some(&scrut.ty), fr) { continue; }
                    if let Some(g) = &a.guard { if !self.truth(g, fr)? { continue; } }
                    return match &a.body { HArmBody::Expr(e) => self.expr(e, fr), HArmBody::Block(b) => { self.block(b, fr)?; Ok(V::Unit) } HArmBody::Valued(b, e) => { self.block(b, fr)?; self.expr(e, fr) } };
                }
                return stop("this match");
            }
            H::None => V::O(None),
            H::Some(x) => opt(Some(self.expr(x, fr)?)),
            H::Try(x) => match self.expr(x, fr) {
                Ok(V::O(Some(v))) if matches!(x.ty, Ty::Opt(_)) => (*v).clone(),
                Ok(V::O(None)) if matches!(x.ty, Ty::Opt(_)) => return Err(Flow::Return(V::O(None))),
                Err(Flow::Raise(v)) => return Err(Flow::Prop(v)),
                r => r?,
            },
            H::Catch { value, bind, handler } => match self.expr(value, fr) {
                Ok(V::O(o)) if matches!(value.ty, Ty::Opt(_)) => match o { Some(v) => (*v).clone(), None => self.handle(handler, fr)? },
                Err(Flow::Raise(v)) => { if let Some(l) = bind { fr[*l] = v; } self.handle(handler, fr)? }
                r => r?,
            },
            H::Fallible { body, value, .. } => {
                let r = self.block(body, fr).and_then(|()| match value { Some(v) => self.expr(v, fr), None => Ok(V::Unit) });
                match r { Err(Flow::Prop(v)) => return Err(Flow::Raise(v)), r => r? }
            }
            H::Field(x, i) => match self.expr(x, fr)?.list().get(*i) { Some(v) => v.clone(), None => return stop("this field") },
            H::Index { arr, index: i, from_end } => { let a = self.expr(arr, fr)?; let i = self.expr(i, fr)?.int(); let V::A(a) = &a else { return stop("this index") }; a[index(i, *from_end, a.len())?].clone() }
            H::Key { map, key: k } => { let m = self.expr(map, fr)?; let k = self.expr(k, fr)?; let V::M(m) = &m else { return stop("this map") }; match m.get(&k) { Some(v) => v.clone(), _ => { let mut t = String::new(); self.show(&k, None, true, &mut t); return panic(format!("key {t} is not in the map")); } } }
            H::IfElse(c, a, b) => if self.truth(c, fr)? { self.expr(a, fr)? } else { self.expr(b, fr)? },
            H::LogWrite(_) => return stop("std.log"),
            H::ApiDoc(_) => return stop("OpenAPI"), H::WriteBytes { .. } => return stop("writing bytes in place"),
        })
    }
    fn handle(&mut self, h: &'a HHandler, fr: &mut Vec<V<'a>>) -> R<'a, V<'a>> {
        match h { HHandler::Value(e) => self.expr(e, fr), HHandler::Jump(x) => { self.stmt(x, fr)?; Ok(V::Unit) } HHandler::Block(b, v) => { self.block(b, fr)?; match v { Some(v) => self.expr(v, fr), None => Ok(V::Unit) } } }
    }
    fn each(&mut self, op: Each, a: &'a HExpr, init: Option<&'a HExpr>, l: &'a HLambda, fr: &mut Vec<V<'a>>) -> R<'a, V<'a>> {
        let V::A(a) = self.expr(a, fr)? else { return stop("this list operation") };
        let mut acc = match init { Some(e) => self.expr(e, fr)?, None => V::Unit };
        let mut out = Vec::new();
        for x in a.iter() {
            self.tick()?;
            if op == Each::Reduce { fr[l.params[0]] = acc.clone(); fr[l.params[1]] = x.clone(); acc = self.expr(&l.body, fr)?; continue; }
            fr[l.params[0]] = x.clone();
            let r = self.expr(&l.body, fr)?;
            let yes = matches!(r, V::B(true));
            match op {
                Each::Map => out.push(r), Each::SortBy => out.push(V::T(Rc::new(vec![r, x.clone()]))),
                Each::Filter => if yes { out.push(x.clone()) },
                Each::Any => if yes { return Ok(V::B(true)) }, Each::All => if !yes { return Ok(V::B(false)) },
                Each::Find => if yes { return Ok(opt(Some(x.clone()))) },
                Each::Reduce => {}
            }
        }
        Ok(match op {
            Each::Reduce => acc, Each::Any => V::B(false), Each::All => V::B(true), Each::Find => V::O(None),
            Each::SortBy => { out.sort_by(|a, b| a.list()[0].order(&b.list()[0]).unwrap_or(Ordering::Equal)); arr(out.iter().map(|p| p.list()[1].clone()).collect()) }
            _ => arr(out),
        })
    }
    fn builtin(&mut self, b: Builtin, xs: &'a [HExpr], ty: &'a Ty, fr: &mut Vec<V<'a>>) -> R<'a, V<'a>> {
        let a = self.args(xs, fr)?;
        let f = |i: usize| match &a[i] { V::F(x) => *x, _ => f64::NAN };
        Ok(match b {
            Builtin::Print(to) => {
                let mut o = String::new();
                for (i, v) in a.iter().enumerate() { if i > 0 { o.push(' '); } self.show(v, None, false, &mut o); }
                o.push('\n');
                if to == Out::Stderr { if self.err.len() <= TEXT { self.err.push_str(&o); } } else { self.out.push_str(&o); if self.out.len() > OUTPUT { self.out = short(std::mem::take(&mut self.out), OUTPUT); return stop("a program that prints this much"); } }
                V::Unit
            }
            Builtin::Panic => return panic(a[0].str().to_string()),
            Builtin::ArrCount => V::Int(a[0].list().len() as i64),
            Builtin::SumInt => { let mut t = 0i64; for x in a[0].list() { t = match t.checked_add(x.int()) { Some(v) => v, None => return panic(format!("integer overflow: {t} + {}", x.int())) }; } V::Int(t) }
            Builtin::SumFloat => {
                let (mut t, mut c) = (0.0f64, 0.0f64);
                for x in a[0].list() { let V::F(x) = *x else { continue }; let n = t + x; if t.abs() >= x.abs() { c += (t - n) + x } else { c += (x - n) + t } t = n; }
                V::F(if t.is_finite() { t + c } else { t })
            },
            Builtin::Decimal(op) => self.decimal(op, xs, &a, ty)?,
            Builtin::IntToFloat => V::F(if matches!(xs[0].ty, Ty::Fixed(Fixed::U64)) { a[0].int() as u64 as f64 } else { a[0].int() as f64 }),
            Builtin::FloatToInt => { let x = f(0); if !(x >= -9223372036854775808.0 && x < 9223372036854775808.0) { return panic(format!("float {x} does not fit in int")); } V::Int(x as i64) }
            Builtin::IntAbs => match a[0].int().checked_abs() { Some(v) => V::Int(v), None => return panic(format!("integer overflow: abs({})", a[0].int())) },
            Builtin::FloatAbs => V::F(f(0).abs()), Builtin::Sqrt => V::F(f(0).sqrt()), Builtin::Trunc => V::F(f(0).trunc()), Builtin::Ceil => V::F(f(0).ceil()),
            Builtin::Floor => V::F(f(0).floor()), Builtin::Round => V::F(f(0).round()),
            Builtin::IntTo => match ty { Ty::Fixed(Fixed::U64) => return stop("u64"), _ if matches!(xs[0].ty, Ty::Fixed(Fixed::U64)) => return stop("u64"),
                Ty::Fixed(t) if !t.holds(a[0].int() as i128) => return panic(format!("{} doesn't fit in a {}", a[0].int(), t.name())), _ => a[0].clone() },
            Builtin::IntWrap => match ty { Ty::Fixed(t) => V::Int(wrap(a[0].int(), *t)), _ => a[0].clone() },
            Builtin::Wrapping(w) => {
                let (x, y) = (a[0].int(), a.get(1).map_or(0, |v| v.int()));
                let v = match w { Wrap::Add => x.wrapping_add(y), Wrap::Sub => x.wrapping_sub(y), Wrap::Mul => x.wrapping_mul(y), Wrap::Neg => x.wrapping_neg() };
                if *ty == Ty::Fixed(Fixed::U64) { return stop("u64"); }
                V::Int(if let Ty::Fixed(t) = ty { wrap(v, *t) } else { v })
            }
            Builtin::Enumerate => arr(a[0].list().iter().enumerate().map(|(i, x)| V::T(Rc::new(vec![V::Int(i as i64), x.clone()]))).collect()),
            Builtin::Take => { let n = a[1].int(); if n < 0 { return panic(format!("take({n}): the count can't be negative")); } let l = a[0].list(); arr(l[..l.len().min(n as usize)].to_vec()) }
            Builtin::Flatten if a[0].list().iter().map(|x| x.list().len()).sum::<usize>() > ITEMS => return stop("a list this long"),
            Builtin::Flatten => arr(a[0].list().iter().flat_map(|x| x.list().to_vec()).collect()),
            Builtin::ArrayRepeat => { let n = a[1].int(); if n < 0 { return panic(format!("repeat({n}): the count can't be negative")); } if (n as usize).saturating_mul(a[0].list().len()) > ITEMS { return stop("a list this long"); } arr((0..n).flat_map(|_| a[0].list().iter().cloned()).collect()) }
            Builtin::ArraySlice | Builtin::ArraySliceFrom => {
                let l = a[0].list(); let lo = a[1].int(); let hi = a.get(2).map_or(l.len() as i64, |v| v.int());
                if lo < 0 || hi < lo || hi as usize > l.len() { return panic(format!("slice {lo}..{hi} out of bounds (count {})", l.len())); }
                arr(l[lo as usize..hi as usize].to_vec())
            }
            Builtin::Min | Builtin::Max => { let Some(o) = a[1].order(&a[0]) else { return if nan(&a[0]) || nan(&a[1]) { panic("ordering comparison with NaN") } else { stop("this comparison") } }; if o == if b == Builtin::Min { Ordering::Less } else { Ordering::Greater } { a[1].clone() } else { a[0].clone() } }
            Builtin::ArrContains => V::B(a[0].list().iter().any(|x| x.same(&a[1]))),
            Builtin::Copy => a[0].clone(),
            Builtin::ScratchMark => V::Int(self.scratch.len() as i64),
            Builtin::ScratchPush => { let v = a[0].clone(); self.scratch.push(v); V::Unit }
            Builtin::ScratchTake => { let at = a[0].int() as usize; arr(self.scratch.split_off(at)) }
            Builtin::Map(op) => {
                let V::M(m) = &a[0] else { return stop("this map") };
                match op {
                    MapOp::Get => opt(m.get(&a[1]).cloned()), MapOp::Contains => V::B(m.get(&a[1]).is_some()), MapOp::Count => V::Int(m.items.len() as i64),
                    MapOp::Keys => arr(m.items.iter().map(|x| x.0.clone()).collect()), MapOp::Values => arr(m.items.iter().map(|x| x.1.clone()).collect()),
                    MapOp::Pairs => arr(m.items.iter().map(|x| V::T(Rc::new(vec![x.0.clone(), x.1.clone()]))).collect()),
                }
            }
            Builtin::Text(op) => self.text(op, &a)?,
            Builtin::Par(_) => return stop("std.par"),
            _ => return stop("blocks of memory"),
        })
    }
    fn decimal(&mut self, op: DecOp, xs: &'a [HExpr], a: &[V<'a>], ty: &'a Ty) -> R<'a, V<'a>> {
        let wide = |i: usize| xs.get(i).is_some_and(|x| matches!(x.ty, Ty::Fixed(Fixed::U64)));
        let units = |v: &V| match v { V::Dec(x, _) => *x, V::Int(i) => *i as i128, _ => 0 };
        let (from, to, x) = (scale(&xs[0].ty), scale(ty), if wide(0) { a[0].int() as u64 as i128 } else { units(&a[0]) });
        let big = || Flow::Stop("decimals this large".into());
        let y = if wide(1) { a[1].int() as u64 as i128 } else { a.get(1).map(units).unwrap_or(0) };
        let d = |v| V::Dec(v, to);
        Ok(match op {
            DecOp::Add => d(x + y), DecOp::Sub => d(x - y), DecOp::Mul => d(x.checked_mul(y).ok_or_else(big)?),
            DecOp::Neg => d(-x), DecOp::Abs => d(x.abs()),
            DecOp::Widen => d(x.checked_mul(pow(to - from).ok_or_else(big)?).ok_or_else(big)?),
            DecOp::Round(m) => d(divide(x, 1, i64::from(to) - i64::from(from), m).ok_or_else(big)?),
            DecOp::Div { mode, checked } => {
                if y == 0 { return if checked { Ok(V::O(None)) } else { panic("decimal division by zero") }; }
                let q = d(divide(x, y, i64::from(to) - i64::from(from) + i64::from(scale(&xs[1].ty)), mode).ok_or_else(big)?);
                if checked { opt(Some(q)) } else { q }
            }
            DecOp::Fit { checked } => { let t = dec_of(ty).ok_or_else(big)?; match fit(x, from, t) { Some(v) if checked => opt(Some(d(v))), Some(v) => d(v), None if checked => V::O(None), None => return panic(format!("decimal {} does not fit in {}", dec_text(x, from), t.name())) } }
            DecOp::Read => opt(read_dec(a[0].str(), dec_of(ty).ok_or_else(big)?).map(d)),
            DecOp::ToFloat => V::F(dec_text(x, from).parse().unwrap_or(f64::NAN)),
            DecOp::Units => V::Int(x as i64),
            DecOp::Sum => { let t = dec_of(ty).ok_or_else(big)?; let mut n = 0i128; for v in a[0].list() { n = n.checked_add(units(v)).ok_or_else(big)?; } if fit(n, to, t).is_none() { return panic(format!("decimal overflow: a sum does not fit in {}", t.name())); } d(n) }
        })
    }
    fn text(&mut self, op: TextOp, a: &[V<'a>]) -> R<'a, V<'a>> {
        use TextOp::*;
        let t = a[0].str();
        let u = a.get(1).map_or("", |v| v.str());
        let n = |i: usize| a.get(i).map_or(0, |v| v.int());
        let cut = |i: i64, what: &str| if i < 0 || i as usize > t.len() { panic(format!("slice {what} {i} is out of range for a string of {} bytes", t.len())) }
            else if !t.is_char_boundary(i as usize) {
                let (mut lo, mut hi) = (i as usize, i as usize); while !t.is_char_boundary(lo) { lo -= 1; } while !t.is_char_boundary(hi) { hi += 1; }
                panic(format!("slice {what} {i} is inside the character \"{}\" at bytes {lo} to {}", &t[lo..hi], hi - 1))
            } else { Ok(i as usize) };
        let bytes = |t: &str| arr(t.bytes().map(|b| V::Int(b as i64)).collect());
        Ok(match op {
            Count => V::Int(t.chars().count() as i64), ByteCount => V::Int(t.len() as i64),
            ByteAt => match t.as_bytes().get(usize::try_from(n(1)).unwrap_or(usize::MAX)) { Some(b) => V::Int(*b as i64), None => return panic(format!("byte index {} is out of range for a string of {} bytes", n(1), t.len())) },
            Slice => { let (lo, hi) = (cut(n(1), "start")?, cut(n(2), "end")?); if lo > hi { return panic(format!("slice start {lo} is after its end {hi}")); } s(&t[lo..hi]) }
            SliceFrom => s(&t[cut(n(1), "start")?..]),
            FindFrom => { let at = n(2); if at < 0 || at as usize > t.len() { return panic(format!("find_from offset {at} is out of range for a string of {} bytes", t.len())); }
                let (h, w) = (&t.as_bytes()[at as usize..], u.as_bytes()); opt(if w.is_empty() { Some(0) } else { h.windows(w.len()).position(|x| x == w) }.map(|i| V::Int(i as i64 + at))) }
            FindLast => opt(t.rfind(u).map(|i| V::Int(i as i64))),
            Contains => V::B(t.contains(u)), StartsWith => V::B(t.starts_with(u)), EndsWith => V::B(t.ends_with(u)),
            StripPrefix => opt(t.strip_prefix(u).map(s)), StripSuffix => opt(t.strip_suffix(u).map(s)),
            Split if u.is_empty() => return panic("split needs a separator, not an empty string"), Split => arr(t.split(u).map(s).collect()),
            SplitOnce if u.is_empty() => return panic("split_once needs a separator, not an empty string"),
            SplitOnce => opt(t.split_once(u).map(|(x, y)| V::T(Rc::new(vec![s(x), s(y)])))),
            Lines => arr(t.lines().map(s).collect()), Words => arr(t.split(space).filter(|w| !w.is_empty()).map(s).collect()), Chars => arr(t.chars().map(|c| s(c.to_string())).collect()),
            Trim => s(t.trim_matches(space)), TrimStart => s(t.trim_start_matches(space)), TrimEnd => s(t.trim_end_matches(space)),
            Lower => s(t.to_lowercase()), Upper => s(t.to_uppercase()), AsciiLower => s(t.to_ascii_lowercase()), AsciiUpper => s(t.to_ascii_uppercase()),
            Replace if u.is_empty() => return panic("replace needs text to look for, not an empty string"), Replace => { let to = a[2].str(); if t.len() + t.matches(u).count().saturating_mul(to.len()) > TEXT { return stop("text this long"); } s(t.replace(u, to)) }
            Repeat => { let k = n(1); if k < 0 { return panic(format!("repeat count {k} is negative")); } if (k as usize).saturating_mul(t.len()) > TEXT { return stop("text this long"); } s(t.repeat(k as usize)) }
            Join if a[0].list().iter().map(|x| x.str().len() + u.len()).sum::<usize>() > TEXT => return stop("text this long"),
            Join => s(a[0].list().iter().map(|x| x.str()).collect::<Vec<_>>().join(u)),
            Bytes => bytes(t),
            ToInt => opt(if t.strip_prefix(['+', '-']).unwrap_or(t).bytes().all(|b| b.is_ascii_digit()) { t.parse().ok().map(V::Int) } else { None }),
            ToFloat => opt(if float_ok(t) { t.parse().ok().map(V::F) } else { None }),
            ToStr => match String::from_utf8(a[0].list().iter().map(|b| b.int() as u8).collect()) { Ok(t) => s(t), Err(_) => return stop("bytes that aren't text") },
            JsonPlainEnd => { let at = n(1) as usize; let b = t.as_bytes(); V::Int(b.iter().skip(at).position(|c| matches!(c, b'"' | b'\\') || *c < 0x20).map_or(b.len(), |i| i + at) as i64) }
            JsonKeyIs => { let k = a.last().map_or("", |v| v.str()); V::B(a.len() == 4 && t.as_bytes().get(n(1) as usize..n(2) as usize) == Some(k.as_bytes())) }
        })
    }
}
fn index<'a>(i: i64, end: bool, n: usize) -> R<'a, usize> {
    let at = if end { n as i64 + i } else { i };
    if at < 0 || at as usize >= n { return panic(format!("index {i} out of bounds (count {n})")); }
    Ok(at as usize)
}
fn nan(v: &V) -> bool { match v { V::F(x) => x.is_nan(), V::T(a) | V::R(_, _, a) => a.iter().any(nan), _ => false } }
fn wrap(v: i64, f: Fixed) -> i64 { match f { Fixed::I8 => v as i8 as i64, Fixed::I16 => v as i16 as i64, Fixed::I32 => v as i32 as i64, Fixed::Byte => v as u8 as i64, Fixed::U16 => v as u16 as i64, Fixed::U32 => v as u32 as i64, Fixed::U64 => v } }
