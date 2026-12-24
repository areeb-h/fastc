//! `match` arms on literal keys, dispatched together.
//!
//! A run of consecutive arms whose patterns are string literals, integer
//! literals and ranges, or variants of a sum type (or `|` of those), is one
//! dispatch on the matched value instead of a test per arm, so a match with
//! thousands of arms compiles and runs in time that grows with its size, not
//! its square (a C compiler is slow on a long chain of tests).
//!
//! The values the run's keys can take are split into regions: values that
//! are candidates for the same arms, in order. Each region lists the arms
//! whose keys hold it, up to the first one that can't fail (no guard and no
//! test of a variant's fields), and the dispatch picks the region:
//!
//! - a sum type's variant: a `switch` on its tag;
//! - an integer: a `switch` on the value, with GNU case ranges for ranges,
//!   or, past `MAX_INT_CASES` labels, a static table indexed by the value
//!   when the keys are dense, else a binary search of a static table of
//!   interval starts (`fc_key_bounds_*`);
//! - a string: a `switch` on its length and a comparison of its bytes, or,
//!   past `MAX_INLINE_STRS` strings, a lookup in a static hash table built
//!   here (`fc_str_key_find`, open addressing with its longest probe known).
//!
//! The arms are then written once each, in order, inside a `switch` on the
//! region, each entered at the region it comes first in. An arm that fails
//! (its guard or its fields' test is false) goes on to the next arm of the
//! value's region, or past the run when there is none. So the first arm that
//! matches runs, a guard is evaluated only for an arm whose key matched, and
//! in arm order: exactly as when each arm is tested in turn. Arms of any
//! other kind (a binding, `_`, an option or error pattern) end a run and are
//! tested where they are.
//!
//! When the region is computed (a string, or an integer past the `switch`),
//! a region whose first arm only yields a literal takes it from a static
//! table indexed by the region instead of a case; when every region's does,
//! there is no `switch` at all.

use super::*;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Fewest keys in a run worth a dispatch: below it, the arms are tested
/// in turn.
const MIN_KEYS: usize = 4;
/// Most case labels in a `switch` on an integer itself; past it, a table
/// of interval starts is searched.
const MAX_INT_CASES: usize = 256;
/// Most strings compared inline, by length and then bytes, and most of one
/// length; past either, a hash table.
const MAX_INLINE_STRS: usize = 64;
const MAX_INLINE_PER_LEN: usize = 8;
/// An integer table of every value from the least key to the greatest is
/// used when it holds at most this many entries per interval (plus 64), and
/// at most `DENSE_MAX`.
const DENSE_PER_KEY: usize = 8;
const DENSE_MAX: i128 = 1 << 20;

/// A key: a string, an inclusive interval of integers in the matched type's
/// own order, or a variant's tag.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Str(String),
    Span(i128, i128),
    Tag(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Str,
    /// An integer type: its least and greatest values, and whether its C
    /// type is unsigned.
    Int { min: i128, max: i128, unsigned: bool },
    Tag,
}

/// Values that are candidates for the same arms (indices into the match's
/// arms, in order, ending at the first that can't fail).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Region {
    pub keys: Vec<Key>,
    pub arms: Vec<usize>,
}

#[derive(Debug)]
pub(crate) struct Run {
    pub arms: std::ops::Range<usize>,
    pub kind: Kind,
    pub regions: Vec<Region>,
    /// For each arm of the run: whether its pattern tests more than its
    /// key (a variant's fields).
    residual: Vec<bool>,
    /// For each arm of the run: whether it can fail once its key matched.
    fallible: Vec<bool>,
}

#[derive(Debug)]
pub(crate) enum Segment {
    /// An arm tested on its own.
    Tested(usize),
    Keyed(Run),
}

struct Entry {
    keys: Vec<Key>,
    residual: bool,
    fallible: bool,
}

fn kind_of(prog: &HProgram, ty: &Ty) -> Option<Kind> {
    match ty {
        Ty::Str => Some(Kind::Str),
        Ty::Int => Some(Kind::Int { min: i64::MIN as i128, max: i64::MAX as i128, unsigned: false }),
        Ty::Fixed(f) if f.signed() => {
            let b = f.bits();
            Some(Kind::Int { min: -(1i128 << (b - 1)), max: (1i128 << (b - 1)) - 1, unsigned: false })
        }
        Ty::Fixed(f) => Some(Kind::Int { min: 0, max: (1i128 << f.bits()) - 1, unsigned: true }),
        // A function value's dispatch is written on its own (ADR 0008).
        Ty::Sum(r) if !prog.types[r.id].function => Some(Kind::Tag),
        _ => None,
    }
}

/// An integer pattern's value in its type's order: a `u64` past `int`'s
/// range is held as a negative `i64`.
fn domain(v: i64, unsigned: bool) -> i128 {
    if unsigned { v as u64 as i128 } else { v as i128 }
}

/// The keys `p` matches on, pushed to `out`, and whether it also tests
/// something else; `None` when it isn't a pattern on keys of `kind`.
fn keys_of(p: &HPat, kind: Kind, out: &mut Vec<Key>) -> Option<bool> {
    match (p, kind) {
        (HPat::Str(s), Kind::Str) => out.push(Key::Str(s.clone())),
        (HPat::Int(v), Kind::Int { min, max, unsigned }) => {
            let v = domain(*v, unsigned);
            // The checker refuses a value the type can't hold; it would
            // match nothing.
            if (min..=max).contains(&v) {
                out.push(Key::Span(v, v));
            }
        }
        (HPat::Range { lo, hi, inclusive }, Kind::Int { min, max, unsigned }) => {
            let top = domain(*hi, unsigned) - if *inclusive { 0 } else { 1 };
            let (lo, hi) = (domain(*lo, unsigned).max(min), top.min(max));
            // An empty range matches nothing: no key.
            if lo <= hi {
                out.push(Key::Span(lo, hi));
            }
        }
        (HPat::Variant { tag, fields }, Kind::Tag) => {
            out.push(Key::Tag(*tag));
            return Some(fields.iter().any(|(_, p)| !matches!(p, HPat::Bind(_) | HPat::Wild)));
        }
        (HPat::Or(alts), _) => {
            for a in alts {
                // An alternative binding or testing fields is tested in turn.
                if let HPat::Variant { fields, .. } = a {
                    if fields.iter().any(|(_, p)| !matches!(p, HPat::Wild)) {
                        return None;
                    }
                }
                if keys_of(a, kind, out)? {
                    return None;
                }
            }
        }
        _ => return None,
    }
    Some(false)
}

/// How `arms` of a match on a value of type `ty` are written: runs on keys
/// dispatched together, every other arm tested in turn, in order.
pub(crate) fn segments(prog: &HProgram, ty: &Ty, arms: &[HArm]) -> Vec<Segment> {
    let Some(kind) = kind_of(prog, ty) else { return (0..arms.len()).map(Segment::Tested).collect() };
    let entries: Vec<Option<Entry>> = arms.iter().map(|a| {
        let mut keys = Vec::new();
        keys_of(&a.pat, kind, &mut keys).map(|residual| Entry { keys, residual, fallible: residual || a.guard.is_some() })
    }).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < arms.len() {
        if entries[i].is_none() {
            out.push(Segment::Tested(i));
            i += 1;
            continue;
        }
        let start = i;
        while i < arms.len() && entries[i].is_some() {
            i += 1;
        }
        split(kind, &entries, start..i, &mut out);
    }
    out
}

/// A run of keyed arms, as one dispatch, or halves of it when its regions
/// would list too many arms (integer ranges overlapping under guards).
fn split(kind: Kind, entries: &[Option<Entry>], arms: std::ops::Range<usize>, out: &mut Vec<Segment>) {
    let entry = |i: usize| entries[i].as_ref().expect("a run holds keyed arms");
    let keys: usize = arms.clone().map(|i| entry(i).keys.len()).sum();
    if keys < MIN_KEYS {
        out.extend(arms.map(Segment::Tested));
        return;
    }
    match regions(kind, entries, arms.clone(), 4 * keys + 64) {
        Some(regions) => out.push(Segment::Keyed(Run {
            residual: arms.clone().map(|i| entry(i).residual).collect(),
            fallible: arms.clone().map(|i| entry(i).fallible).collect(),
            arms,
            kind,
            regions,
        })),
        None => {
            let mid = arms.start + arms.len() / 2;
            split(kind, entries, arms.start..mid, out);
            split(kind, entries, mid..arms.end, out);
        }
    }
}

/// The run's regions, in order of their first key; `None` once their arm
/// lists would hold more than `budget` entries.
fn regions(kind: Kind, entries: &[Option<Entry>], arms: std::ops::Range<usize>, budget: usize) -> Option<Vec<Region>> {
    let entry = |i: usize| entries[i].as_ref().expect("a run holds keyed arms");
    // Each distinct list of arms is one region.
    let mut regions: Vec<Region> = Vec::new();
    let mut by_arms: HashMap<Vec<usize>, usize> = HashMap::new();
    let mut add = |key: Key, list: Vec<usize>, regions: &mut Vec<Region>| {
        let r = *by_arms.entry(list.clone()).or_insert_with(|| {
            regions.push(Region { keys: Vec::new(), arms: list });
            regions.len() - 1
        });
        regions[r].keys.push(key);
    };
    if let Kind::Int { .. } = kind {
        // Sweep the interval ends: between two consecutive ends, the same
        // arms hold every value.
        let mut ends: Vec<(i128, bool, usize)> = Vec::new();
        for i in arms.clone() {
            for k in &entry(i).keys {
                let Key::Span(lo, hi) = k else { unreachable!("integer arms have intervals") };
                ends.push((*lo, true, i));
                ends.push((hi + 1, false, i));
            }
        }
        ends.sort_unstable();
        let mut open: BTreeMap<usize, u32> = BTreeMap::new();
        let mut spans: Vec<(i128, i128, Vec<usize>)> = Vec::new();
        let mut listed = 0;
        let mut k = 0;
        while k < ends.len() {
            let at = ends[k].0;
            while k < ends.len() && ends[k].0 == at {
                let (_, start, i) = ends[k];
                if start {
                    *open.entry(i).or_insert(0) += 1;
                } else if let Some(n) = open.get_mut(&i) {
                    *n -= 1;
                    if *n == 0 {
                        open.remove(&i);
                    }
                }
                k += 1;
            }
            // Past the last end no interval is open.
            let Some(&(next, _, _)) = ends.get(k) else { break };
            let mut list = Vec::new();
            for &i in open.keys() {
                list.push(i);
                listed += 1;
                if listed > budget {
                    return None;
                }
                if !entry(i).fallible {
                    break;
                }
            }
            if list.is_empty() {
                continue;
            }
            match spans.last_mut() {
                Some(last) if last.1 + 1 == at && last.2 == list => last.1 = next - 1,
                _ => spans.push((at, next - 1, list)),
            }
        }
        for (lo, hi, list) in spans {
            add(Key::Span(lo, hi), list, &mut regions);
        }
    } else {
        // Each string or tag, with the arms holding it up to the first
        // that can't fail.
        let mut lists: Vec<(Key, Vec<usize>, bool)> = Vec::new();
        let mut index: HashMap<Key, usize> = HashMap::new();
        for i in arms.clone() {
            let e = entry(i);
            let mut seen = HashSet::new();
            for k in &e.keys {
                if !seen.insert(k) {
                    continue;
                }
                let at = *index.entry(k.clone()).or_insert_with(|| {
                    lists.push((k.clone(), Vec::new(), false));
                    lists.len() - 1
                });
                let (_, list, closed) = &mut lists[at];
                if !*closed {
                    list.push(i);
                    *closed = !e.fallible;
                }
            }
        }
        for (key, list, _) in lists {
            add(key, list, &mut regions);
        }
    }
    Some(regions)
}

/// FNV-1a over a string's bytes, from its length: the hash
/// `fc_str_key_find` (runtime/src/rt.c) computes.
fn key_hash(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ bytes.len() as u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// An open-addressing table of `keys` (each with its region) at most half
/// full: its slots and the longest probe any key takes.
fn hash_slots(keys: &[(&str, usize)]) -> (Vec<Option<(String, usize)>>, usize) {
    let size = (keys.len() * 2).next_power_of_two().max(8);
    let mut slots: Vec<Option<(String, usize)>> = vec![None; size];
    let mut longest = 0;
    for &(text, region) in keys {
        let mut at = key_hash(text.as_bytes()) as usize & (size - 1);
        let mut probe = 1;
        while slots[at].is_some() {
            at = (at + 1) & (size - 1);
            probe += 1;
        }
        slots[at] = Some((text.to_string(), region));
        longest = longest.max(probe);
    }
    (slots, longest)
}

impl Gen<'_> {
    fn key_table(&mut self) -> String {
        self.key_tables += 1;
        format!("fc_keys{}", self.key_tables)
    }

    /// An integer of the matched type in C.
    fn key_int(v: i128, st: &Ty) -> String {
        // `as i64` keeps a `u64` past `int`'s range as its negative `i64`,
        // the form `int_lit` writes unsigned.
        int_lit(v as i64, st)
    }

    /// Sets `r` to the index of the region of the string `sn`, or leaves it
    /// at -1.
    fn str_key_index(&mut self, run: &Run, sn: &str, r: &str) {
        let keys: Vec<(&str, usize)> = run.regions.iter().enumerate().flat_map(|(ri, region)| {
            region.keys.iter().map(move |k| match k {
                Key::Str(s) => (s.as_str(), ri),
                _ => unreachable!("string arms have strings"),
            })
        }).collect();
        let mut by_len: BTreeMap<usize, Vec<(&str, usize)>> = BTreeMap::new();
        for &(s, ri) in &keys {
            by_len.entry(s.len()).or_default().push((s, ri));
        }
        if keys.len() <= MAX_INLINE_STRS && by_len.values().all(|g| g.len() <= MAX_INLINE_PER_LEN) {
            self.line(format!("switch (({sn})->len) {{"));
            for (len, group) in by_len {
                self.line(format!("case {len}:"));
                self.indent += 1;
                for (s, ri) in group {
                    if len == 0 {
                        self.line(format!("{r} = {ri};"));
                    } else {
                        self.line(format!("if (memcmp(({sn})->ptr, {}, {len}) == 0) {{ {r} = {ri}; break; }}", c_str(s)));
                    }
                }
                self.line("break;");
                self.indent -= 1;
            }
            self.line("default: break;");
            self.line("}");
            return;
        }
        let (slots, longest) = hash_slots(&keys);
        let longest_key = keys.iter().map(|(s, _)| s.len()).max().unwrap_or(0);
        let table = self.key_table();
        let rows: Vec<String> = slots.iter().map(|slot| match slot {
            Some((s, ri)) => format!("{{ {}, {}, {ri} }}", c_str(s), s.len()),
            None => "{ NULL, 0, -1 }".to_string(),
        }).collect();
        let _ = writeln!(self.statics, "static const FcStrKey {table}[{}] = {{\n{}\n}};", slots.len(), rows.join(",\n"));
        self.line(format!("{r} = fc_str_key_find({sn}, {table}, {}, {longest}, {longest_key});", slots.len() - 1));
    }

    /// Sets `r` to the index of the region of the integer `sn`, or -1: from
    /// a table of every value between the least and greatest key when the
    /// keys are dense, else by a binary search of the starts of the
    /// intervals covering the type.
    fn int_key_index(&mut self, run: &Run, sn: &str, r: &str) {
        let Kind::Int { min, max, unsigned } = run.kind else { unreachable!("an integer run") };
        let mut spans: Vec<(i128, i128, i64)> = run.regions.iter().enumerate().flat_map(|(ri, region)| {
            region.keys.iter().map(move |k| match k {
                Key::Span(lo, hi) => (*lo, *hi, ri as i64),
                _ => unreachable!("integer arms have intervals"),
            })
        }).collect();
        spans.sort_unstable();
        let (first, last) = (spans[0].0, spans[spans.len() - 1].1);
        let width = last - first + 1;
        if width <= (DENSE_PER_KEY * spans.len()) as i128 + 64 && width <= DENSE_MAX {
            // The offset from the least key, in unsigned arithmetic: a value
            // below it wraps past every entry.
            let mut regions = vec![-1i64; width as usize];
            for (lo, hi, ri) in spans {
                for v in lo..=hi {
                    regions[(v - first) as usize] = ri;
                }
            }
            let table = self.key_table();
            let entries: Vec<String> = regions.iter().map(|v| v.to_string()).collect();
            let _ = writeln!(self.statics, "static const int32_t {table}[{width}] = {{ {} }};", entries.join(", "));
            let wide = if unsigned { format!("(uint64_t)({sn})") } else { format!("(uint64_t)(int64_t)({sn})") };
            let offset = format!("({wide} - UINT64_C({}))", first as i64 as u64);
            self.line(format!("{r} = {offset} < UINT64_C({width}) ? {table}[{offset}] : -1;"));
            return;
        }
        let (mut starts, mut regions) = (Vec::new(), Vec::new());
        let mut at = min;
        for (lo, hi, ri) in spans {
            if lo > at {
                starts.push(at);
                regions.push(-1);
            }
            starts.push(lo);
            regions.push(ri);
            at = hi + 1;
        }
        if at <= max {
            starts.push(at);
            regions.push(-1);
        }
        let (ct, find, wide) = if unsigned {
            ("uint64_t", "fc_key_bounds_u64", Ty::Fixed(Fixed::U64))
        } else {
            ("int64_t", "fc_key_bounds_i64", Ty::Int)
        };
        let starts_table = self.key_table();
        let regions_table = self.key_table();
        let starts: Vec<String> = starts.iter().map(|v| Self::key_int(*v, &wide)).collect();
        let regions: Vec<String> = regions.iter().map(|v| v.to_string()).collect();
        let _ = writeln!(self.statics, "static const {ct} {starts_table}[{}] = {{ {} }};", starts.len(), starts.join(", "));
        let _ = writeln!(self.statics, "static const int32_t {regions_table}[{}] = {{ {} }};", regions.len(), regions.join(", "));
        self.line(format!("{r} = {regions_table}[{find}(({ct})({sn}), {starts_table}, {})];", starts.len()));
    }

    /// The C value of an arm body that is only a literal of type `ty`.
    fn literal_body<'a>(arm: &'a HArm, ty: &Ty) -> Option<&'a HExpr> {
        let HArmBody::Expr(e) = &arm.body else { return None };
        let literal = match &e.kind {
            HExprKind::Int(_) => matches!(ty, Ty::Int | Ty::Fixed(_)),
            HExprKind::Bool(_) => *ty == Ty::Bool,
            HExprKind::Str(_) => *ty == Ty::Str,
            _ => false,
        };
        (literal && e.ty == *ty && arm.guard.is_none()).then_some(e)
    }

    /// A run on keys, dispatched (see the module's comment).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn keyed_run(&mut self, run: &Run, arms: &[HArm], sn: &str, st: &Ty, ty: &Ty,
        result: &Option<String>, end: &str) {
        let p = self.tmp();
        let cases: usize = run.regions.iter().map(|r| r.keys.len()).sum();
        let computed = match run.kind {
            Kind::Str => true,
            Kind::Int { .. } => cases > MAX_INT_CASES,
            Kind::Tag => false,
        };
        let sel = if computed {
            let r = format!("{p}_k");
            self.line(format!("int64_t {r} = -1;"));
            match run.kind {
                Kind::Str => self.str_key_index(run, sn, &r),
                _ => self.int_key_index(run, sn, &r),
            }
            r
        } else if run.kind == Kind::Tag {
            format!("{sn}.tag")
        } else {
            sn.to_string()
        };
        let labels = |ri: usize| -> Vec<String> {
            if computed {
                return vec![format!("case {ri}:")];
            }
            run.regions[ri].keys.iter().map(|k| match k {
                Key::Tag(t) => format!("case {t}u:"),
                Key::Span(a, b) if a == b => format!("case {}:", Self::key_int(*a, st)),
                Key::Span(a, b) => format!("case {} ... {}:", Self::key_int(*a, st), Self::key_int(*b, st)),
                Key::Str(_) => unreachable!("strings are dispatched on their region"),
            }).collect()
        };

        // A region whose first arm only yields a literal (and so can't
        // fail) takes it from a table indexed by the region; the `switch`
        // below only has the other regions. A C compiler is slow on a
        // `switch` of thousands of cases each giving a constant.
        let literal = |ri: usize| result.is_some() && !run.residual[run.regions[ri].arms[0] - run.arms.start]
            && Self::literal_body(&arms[run.regions[ri].arms[0]], ty).is_some();
        let tabled: Vec<bool> = (0..run.regions.len()).map(|ri| computed && literal(ri)).collect();
        if tabled.iter().any(|&t| t) {
            let mut values = Vec::new();
            for (ri, region) in run.regions.iter().enumerate() {
                if !tabled[ri] {
                    values.push(self.zero(ty));
                    continue;
                }
                let e = Self::literal_body(&arms[region.arms[0]], ty).expect("a tabled region");
                values.push(match &e.kind {
                    HExprKind::Int(v) => int_lit(*v, ty),
                    HExprKind::Bool(b) => (if *b { "true" } else { "false" }).to_string(),
                    HExprKind::Str(s) => self.shared_lit(s),
                    _ => unreachable!("a literal body"),
                });
            }
            let table = self.key_table();
            let _ = writeln!(self.statics, "static {} const {table}[{}] = {{ {} }};", self.ctype(ty), values.len(), values.join(", "));
            let value = format!("{table}[{sel}]");
            let value = if ty.needs_drop() { self.retain(ty, &value) } else { value };
            let r = result.as_ref().expect("a tabled region has a result");
            let test = if tabled.iter().all(|&t| t) {
                format!("{sel} >= 0")
            } else {
                let flags = self.key_table();
                let bits: Vec<&str> = tabled.iter().map(|&t| if t { "1" } else { "0" }).collect();
                let _ = writeln!(self.statics, "static const unsigned char {flags}[{}] = {{ {} }};", bits.len(), bits.join(", "));
                format!("{sel} >= 0 && {flags}[{sel}]")
            };
            self.line(format!("if ({test}) {{ {r} = {value}; goto {end}; }}"));
            if tabled.iter().all(|&t| t) {
                return;
            }
        }

        // Where each arm is entered, and where each goes when it fails.
        let mut firsts: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut next: HashMap<usize, Vec<(usize, Option<usize>)>> = HashMap::new();
        for (ri, region) in run.regions.iter().enumerate() {
            if tabled[ri] {
                continue;
            }
            firsts.entry(region.arms[0]).or_default().push(ri);
            for (k, &i) in region.arms.iter().enumerate() {
                if run.fallible[i - run.arms.start] {
                    next.entry(i).or_default().push((ri, region.arms.get(k + 1).copied()));
                }
            }
        }
        let targeted: HashSet<usize> = next.values().flatten().filter_map(|(_, n)| *n).collect();
        let past = format!("{p}_x");
        let mut past_used = false;
        let go = |n: Option<usize>, past_used: &mut bool| match n {
            Some(j) => format!("goto {p}_a{j};"),
            None => {
                *past_used = true;
                format!("goto {past};")
            }
        };
        self.line(format!("switch ({sel}) {{"));
        self.line("default: break;");
        self.switches += 1;
        for i in run.arms.clone() {
            for &ri in firsts.get(&i).map(Vec::as_slice).unwrap_or(&[]) {
                for l in labels(ri) {
                    self.line(l);
                }
            }
            let entered = firsts.contains_key(&i);
            if !entered && !targeted.contains(&i) {
                // Every value it holds is an earlier arm's or the table's.
                continue;
            }
            if targeted.contains(&i) {
                self.line(format!("{p}_a{i}:;"));
            }
            let arm = &arms[i];
            let mut binds = Vec::new();
            // A string pattern binds nothing, and its literals are compared
            // by the dispatch: no `FcStrX` for them.
            let test = match run.kind {
                Kind::Str => None,
                _ => self.pat_test(&arm.pat, sn, st, &mut binds),
            };
            let head = match (&test, run.residual[i - run.arms.start]) {
                (Some(t), true) => format!("if ({}) {{", bare(t)),
                _ => "{".to_string(),
            };
            self.arm(arm, head, binds, ty, result, end);
            let Some(ways) = next.get(&i) else { continue };
            let mut targets: Vec<Option<usize>> = Vec::new();
            for (_, n) in ways {
                if !targets.contains(n) {
                    targets.push(*n);
                }
            }
            if let [only] = targets.as_slice() {
                let line = go(*only, &mut past_used);
                self.line(line);
                continue;
            }
            self.line(format!("switch ({sel}) {{"));
            for target in targets {
                for &(ri, n) in ways {
                    if n == target {
                        for l in labels(ri) {
                            self.line(l);
                        }
                    }
                }
                let line = go(target, &mut past_used);
                self.line(format!("    {line}"));
            }
            let line = go(None, &mut past_used);
            self.line(format!("default: {line}"));
            self.line("}");
        }
        self.switches -= 1;
        self.line("}");
        if past_used {
            self.line(format!("{past}:;"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arms_of(src: &str) -> (HProgram, usize) {
        let source = format!("{src}\nfn main() {{}}\n");
        let file = fastc_syntax::SourceFile::new("keys.fc", source.clone());
        let (ast, errors) = fastc_syntax::parse(&source);
        assert!(errors.is_empty(), "{errors:?}");
        let p = fastc_check::check(&ast, &file).expect("valid source");
        let i = p.fns.iter().position(|f| f.name == "f").expect("f");
        (p, i)
    }

    fn plan(src: &str) -> Vec<Segment> {
        let (p, i) = arms_of(src);
        let f = &p.fns[i];
        let [stmt] = f.body.stmts.as_slice() else { panic!("one statement") };
        let HStmtKind::Return(Some(HExpr { kind: HExprKind::Match { scrut, arms }, .. })) = &stmt.kind else { panic!("a match") };
        segments(&p, &scrut.ty, arms)
    }

    fn keyed(s: &Segment) -> &Run {
        match s {
            Segment::Keyed(r) => r,
            Segment::Tested(i) => panic!("arm {i} tested"),
        }
    }

    #[test]
    fn short_runs_are_tested_in_turn() {
        let segs = plan("fn f(s: str) -> int = match s {\n\"a\" => 1\n\"b\" => 2\n_ => 0\n}");
        assert!(segs.iter().all(|s| matches!(s, Segment::Tested(_))));
    }

    #[test]
    fn regions_list_arms_to_the_first_that_cannot_fail() {
        let segs = plan("fn f(s: str) -> int = match s {\n\"a\" if s.count() > 3 => 1\n\"b\" | \"a\" if s.count() > 1 => 2\n\"c\" => 3\n\"a\" => 4\n\"d\" => 5\nx => x.count()\n}");
        assert_eq!(segs.len(), 2);
        let run = keyed(&segs[0]);
        assert_eq!(run.arms, 0..5);
        let a = run.regions.iter().find(|r| r.keys.contains(&Key::Str("a".into()))).unwrap();
        assert_eq!(a.arms, vec![0, 1, 3]);
        let b = run.regions.iter().find(|r| r.keys.contains(&Key::Str("b".into()))).unwrap();
        assert_eq!(b.arms, vec![1]);
        assert_eq!(run.fallible, vec![true, true, false, false, false]);
        assert!(matches!(segs[1], Segment::Tested(5)));
    }

    #[test]
    fn integer_intervals_split_where_arms_change() {
        let segs = plan("fn f(n: int) -> int = match n {\n0..10 if n > 4 => 1\n3 => 2\n5..=20 => 3\n7 | 30 => 4\n_ => 0\n}");
        let run = keyed(&segs[0]);
        let find = |v: i128| run.regions.iter().find(|r| r.keys.iter().any(|k| matches!(k, Key::Span(a, b) if *a <= v && v <= *b)));
        assert_eq!(find(0).unwrap().arms, vec![0]);
        assert_eq!(find(3).unwrap().arms, vec![0, 1]);
        assert_eq!(find(5).unwrap().arms, vec![0, 2]);
        assert_eq!(find(7).unwrap().arms, vec![0, 2]);
        assert_eq!(find(10).unwrap().arms, vec![2]);
        assert_eq!(find(30).unwrap().arms, vec![3]);
        assert!(find(21).is_none());
        assert!(find(-1).is_none());
    }

    #[test]
    fn overlapping_guarded_ranges_stay_within_budget() {
        let mut src = String::from("fn f(n: int) -> int = match n {\n");
        for i in 0..400 {
            src += &format!("{}..={} if n % {} == 0 => {i}\n", -i, i, i + 2);
        }
        src += "_ => 0\n}";
        let segs = plan(&src);
        let listed: usize = segs.iter().map(|s| match s {
            Segment::Keyed(r) => r.regions.iter().map(|g| g.arms.len()).sum(),
            Segment::Tested(_) => 1,
        }).sum();
        assert!(listed <= 4 * 400 + 64 * segs.len(), "{listed}");
        // Every arm is still written, in order.
        let mut order = Vec::new();
        for s in &segs {
            match s {
                Segment::Keyed(r) => order.extend(r.arms.clone()),
                Segment::Tested(i) => order.push(*i),
            }
        }
        assert_eq!(order, (0..401).collect::<Vec<_>>());
    }

    #[test]
    fn hash_slots_hold_every_key_within_the_longest_probe() {
        let names: Vec<String> = (0..5000).map(|i| format!("k{i}")).collect();
        let keys: Vec<(&str, usize)> = names.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
        let (slots, longest) = hash_slots(&keys);
        assert!(slots.len() >= 2 * keys.len());
        for &(s, ri) in &keys {
            let mut at = key_hash(s.as_bytes()) as usize & (slots.len() - 1);
            let mut found = None;
            for _ in 0..longest {
                match &slots[at] {
                    Some((t, r)) if t == s => { found = Some(*r); break; }
                    Some(_) => at = (at + 1) & (slots.len() - 1),
                    None => break,
                }
            }
            assert_eq!(found, Some(ri), "{s}");
        }
    }
}
