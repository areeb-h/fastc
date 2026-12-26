//! The ownership operations in generated C, for `fastc explain resources`
//! (ADR 0067, slice O1). This reads the finished C text instead of hooking
//! the emitter, so explaining a program can't change the code it explains.
//! It relies on the emitter's conventions: each function definition starts
//! at column 0 under a `#line` directive, each statement is preceded by
//! one, and locals are named `name_id`.
use crate::c::fn_name;
use fastc_check::hir::{HFn, HProgram, LocalId};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    /// Shares a value, adding a reference.
    Retain,
    /// Drops a reference, freeing the value with the last one.
    Release,
    /// Makes a new managed value.
    Create,
    /// Copies the value first if anything else shares it.
    CopyIfShared,
    /// A loop reads the array without a snapshot (ADR 0067, O2); no
    /// runtime operation.
    Borrow,
    /// A local's reference handed over at its last use, the local cleared
    /// (ADR 0067, O3); no count changes.
    Move,
    /// A pipeline run as one loop, building no temporary arrays (ADR
    /// 0067, RI1); no runtime operation.
    Fused,
    /// The array a chain's stage or a candidate for reuse built: `target`
    /// is it, and `operand` the fact it belongs to (`chain 2`, `reuse 0`).
    /// Only in C emitted for `explain`; no runtime operation.
    Stage,
    /// A `map` or `filter` that writes into its source's storage when it
    /// is unshared (ADR 0067, O4): `operand` is the source, `call` the
    /// array built only when it is shared or a view.
    Reuse,
    /// Entering a region (ADR 0067, O5): `operand` is its C variable.
    /// Values made until it is left come from its chunks.
    Region,
    /// A `.copy()` (ADR 0067, O5): a deep copy, made outside the regions
    /// the binding it is stored in is older than.
    Copy,
    /// `memory.alloc` (ADR 0067, O6): an owned block, freed only by
    /// `BlockFree`.
    BlockAlloc,
    /// `memory.free`: the block's one owner gives it back.
    BlockFree,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Op {
    /// The function's index in `HProgram::fns`.
    pub function: usize,
    /// The .fc line of the statement the C belongs to.
    pub line: usize,
    pub kind: OpKind,
    /// The runtime function or generated helper called.
    pub call: String,
    /// The C variable the result is stored in, if any.
    pub target: Option<String>,
    /// The first argument, as written.
    pub operand: String,
    /// The emitter marked this as the loop snapshot.
    pub snapshot: bool,
    /// Runs only when the task is cancelled while suspended here: a
    /// resumable function unwinding (ADR 0107, C1).
    pub cancel: bool,
}

/// Runtime functions that return a new managed value. Kept complete by
/// `every_runtime_constructor_is_classified`.
const CREATES: &[&str] = &[
    "fc_arr_new", "fc_arr_repeat", "fc_block_to_array", "fc_scratch_take", "fc_arr_slice", "fc_arr_slice_from", "fc_arr_sort_by", "fc_arr_take", "fc_arr_flatten",
    "fc_buf_finish", "fc_cstr_bytes", "fc_map_copy", "fc_map_keys", "fc_map_new", "fc_map_pairs", "fc_map_values",
    "fc_str_ascii_lower", "fc_str_ascii_upper", "fc_str_bytes", "fc_str_chars", "fc_str_join", "fc_str_lines", "fc_str_lower", "fc_str_new",
    "fc_str_repeat", "fc_str_replace", "fc_str_slice", "fc_str_slice_from", "fc_str_split", "fc_str_trim",
    "fc_str_trim_end", "fc_str_trim_start", "fc_str_upper", "fc_str_words",
];

fn classify(name: &str) -> Option<OpKind> {
    if (name.starts_with("fc_") && name.ends_with("_retain")) || name.ends_with("_ret") {
        Some(OpKind::Retain)
    } else if (name.starts_with("fc_") && name.ends_with("_release")) || name.ends_with("_rel") {
        Some(OpKind::Release)
    } else if name == "FC_MOVE" || (name.starts_with("fc_") && name.ends_with("_moved")) {
        Some(OpKind::Move)
    } else if name == "fc_region_enter" {
        Some(OpKind::Region)
    } else if name == "fc_block_alloc" {
        Some(OpKind::BlockAlloc)
    } else if name == "fc_block_free" {
        Some(OpKind::BlockFree)
    } else if name == "fc_val_copy" {
        Some(OpKind::Copy)
    } else if name == "fc_arr_unique" || name == "fc_map_unique" {
        Some(OpKind::CopyIfShared)
    } else if CREATES.contains(&name) {
        Some(OpKind::Create)
    } else {
        None
    }
}

fn ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The identifier ending just before byte `end`.
fn ident_before(s: &str, end: usize) -> &str {
    let b = s.as_bytes();
    let mut start = end;
    while start > 0 && ident_char(b[start - 1]) {
        start -= 1;
    }
    &s[start..end]
}

/// The call's first argument: the text after `(` up to a top-level `,` or
/// the closing `)`.
fn first_argument(s: &str) -> &str {
    let mut depth = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return s[..i].trim(),
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => return s[..i].trim(),
            _ => {}
        }
    }
    s.trim()
}

/// The call's arguments after the first, split at top-level commas.
fn later_arguments(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0usize, None);
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => break,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                if let Some(st) = start {
                    out.push(s[st..i].trim());
                }
                start = Some(i + 1);
            }
            _ => {}
        }
    }
    if let Some(st) = start {
        let end = s[st..].find(')').map_or(s.len(), |e| st + e);
        out.push(s[st..end].trim());
    }
    out
}

/// Every classified call on one line of C. A move's operand is the local
/// moved: `FC_MOVE(fc_arr_moved, xs_0, xs_0_mv, "xs")`.
fn calls(text: &str, function: usize, line: usize, out: &mut Vec<Op>) {
    let snapshot = text.contains("/* snapshot:");
    for (open, _) in text.match_indices('(') {
        let name = ident_before(text, open);
        let Some(kind) = classify(name) else { continue };
        let before = text[..open - name.len()].trim_end();
        let target = before.strip_suffix('=').filter(|s| !s.ends_with(['=', '!', '<', '>']))
            .map(|s| ident_before(s.trim_end(), s.trim_end().len()).to_string())
            .filter(|t| !t.is_empty());
        let rest = &text[open + 1..];
        let operand = if kind == OpKind::Move {
            later_arguments(rest).first().copied().unwrap_or_default()
        } else if kind == OpKind::Copy {
            later_arguments(rest).get(2).copied().unwrap_or_default()
        } else {
            first_argument(rest)
        };
        out.push(Op {
            function, line, kind, call: name.to_string(), target,
            operand: operand.to_string(), snapshot: snapshot && kind == OpKind::Retain, cancel: false,
        });
    }
}

/// A loop reading its array without a snapshot: `FcArr *t1 = xs_0; /* borrowed: … */`.
fn borrow(text: &str, function: usize, line: usize, out: &mut Vec<Op>) {
    let Some(code) = text.split_once("/* borrowed:").map(|(code, _)| code.trim()) else { return };
    let Some((left, right)) = code.split_once(" = ") else { return };
    out.push(Op {
        function, line, kind: OpKind::Borrow, call: String::new(),
        target: Some(ident_before(left, left.len()).to_string()),
        operand: right.trim_end_matches(';').trim().to_string(), snapshot: false, cancel: false,
    });
}

/// A fused pipeline's source: `FcArr *t9 = txs_1; /* fused: … */`.
fn fused(text: &str, function: usize, line: usize, out: &mut Vec<Op>) {
    let Some(code) = text.split_once("/* fused:").map(|(code, _)| code.trim()) else { return };
    let Some((left, right)) = code.split_once(" = ") else { return };
    out.push(Op {
        function, line, kind: OpKind::Fused, call: String::new(),
        target: Some(ident_before(left, left.len()).to_string()),
        operand: right.trim_end_matches(';').trim().to_string(), snapshot: false, cancel: false,
    });
}

/// `/* chain stage: t5 of chain 2 */` and `/* reuse candidate: t5 of
/// reuse 0 */`, written for `explain` only.
fn stage(text: &str, function: usize, line: usize, out: &mut Vec<Op>) {
    let text = text.trim();
    let Some(rest) = text.strip_prefix("/* chain stage: ").or_else(|| text.strip_prefix("/* reuse candidate: ")) else { return };
    let Some((target, fact)) = rest.strip_suffix(" */").and_then(|r| r.split_once(" of ")) else { return };
    out.push(Op {
        function, line, kind: OpKind::Stage, call: String::new(),
        target: Some(target.to_string()), operand: fact.to_string(), snapshot: false, cancel: false,
    });
}

/// A reused `map` or `filter`'s source: `FcArr *t7 = xs_0; /* reuse: … */`.
fn reuse(text: &str, function: usize, line: usize, out: &mut Vec<Op>) {
    let Some((code, note)) = text.split_once("/* reuse: a new array ") else { return };
    let Some((left, right)) = code.trim().split_once(" = ") else { return };
    let fallback = note.split(' ').next().unwrap_or_default().to_string();
    out.push(Op {
        function, line, kind: OpKind::Reuse, call: fallback,
        target: Some(ident_before(left, left.len()).to_string()),
        operand: right.trim_end_matches(';').trim().to_string(), snapshot: false, cancel: false,
    });
}

/// The operations in the C `emit` produced for `prog`, in output order.
pub fn scan(prog: &HProgram, c: &str) -> Vec<Op> {
    let names: HashMap<String, usize> = prog.fns.iter().enumerate()
        .filter(|(_, f)| !f.is_generic()).map(|(i, f)| (fn_name(f), i)).collect();
    let mut out = Vec::new();
    let mut current: Option<usize> = None;
    let mut line = 0;
    let mut cancel = false;
    for text in c.lines() {
        if let Some(rest) = text.strip_prefix("#line ") {
            line = rest.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(line);
            continue;
        }
        if !text.starts_with([' ', '\t']) {
            if text == "}" {
                current = None;
            } else if text.ends_with(") {") && !text.starts_with("static") {
                if let Some(open) = text.find('(') {
                    current = names.get(ident_before(text, open)).copied();
                }
            } else if let Some(name) = text.strip_prefix("static int ").and_then(|t| t.split_once("__step(void *fc_p) {")).map(|(n, _)| n) {
                // A resumable function's body is its step (ADR 0107, C1).
                current = names.get(name).copied();
            }
            continue;
        }
        if let Some(f) = current {
            // A resume point's unwinding, from its test to `FC_UNWIND`.
            let trimmed = text.trim();
            if trimmed == "if (fc_rc != FC_DONE) {" || trimmed == "if (fc_task_cancelled()) {" {
                cancel = true;
            }
            let before = out.len();
            borrow(text, f, line, &mut out);
            fused(text, f, line, &mut out);
            stage(text, f, line, &mut out);
            reuse(text, f, line, &mut out);
            calls(text, f, line, &mut out);
            for op in &mut out[before..] { op.cancel = cancel; }
            if trimmed == "FC_UNWIND();" {
                cancel = false;
            }
        }
    }
    out
}

/// The binding a C expression starts with, if it names a local of `f`
/// (`xs_0`, `(b_2).items_`, `&(xs_0)`, `FC_LIVE(xs_0, …)`).
pub fn binding_of(f: &HFn, c: &str) -> Option<LocalId> {
    let c = c.trim_start_matches(['&', '(', '*', ' ']);
    let c = c.strip_prefix("FC_LIVE(").unwrap_or(c);
    // A resumable function's locals live in its frame (ADR 0107, C1).
    let c = c.strip_prefix("fc_fr->").unwrap_or(c);
    let end = c.bytes().position(|b| !ident_char(b)).unwrap_or(c.len());
    let (name, id) = c[..end].rsplit_once('_')?;
    let id: LocalId = id.parse().ok()?;
    (f.locals.get(id)?.name == name).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_runtime_constructor_is_classified() {
        let headers = [include_str!("../../../runtime/include/fastc/rt.h"), include_str!("../../../runtime/include/fastc/scratch.h")];
        for line in headers.iter().flat_map(|h| h.lines()) {
            let decl = line.trim_start_matches("static inline ");
            let Some(rest) = ["FcArr", "FcStr", "FcMap"].iter().find_map(|t| decl.strip_prefix(t)) else { continue };
            // A view returned by value isn't a managed value.
            let Some(rest) = rest.trim_start().strip_prefix('*') else { continue };
            let rest = rest.trim_start();
            let Some(open) = rest.find('(') else { continue };
            let name = &rest[..open];
            if !name.bytes().all(ident_char) {
                continue;
            }
            // Accessors that return a pointer the caller doesn't own: no
            // retain, release or new value, and generated code never calls
            // them (ADR 0080, L1 and L2).
            if ["fc_str_owner", "fc_arr_owner"].contains(&name) {
                continue;
            }
            assert!(classify(name).is_some(), "`{name}` returns a managed value but isn't classified");
        }
    }

    #[test]
    fn calls_are_found_with_their_targets() {
        let mut out = Vec::new();
        calls("    FcArr *t1 = fc_arr_retain(xs_0); /* snapshot: the loop sees the array as it was */", 0, 5, &mut out);
        calls("    fc_arr_release(t1);", 0, 6, &mut out);
        calls("    Bag_rel(b_2);", 0, 21, &mut out);
        calls("    if (a == fc_str_new(x, 1)) {", 0, 7, &mut out);
        calls("    fc_arr_unique(&(xs_0));", 0, 8, &mut out);
        calls("    FcStr * t6 = FC_MOVE(fc_str_moved, name_3, name_3_mv, \"name\");", 0, 10, &mut out);
        borrow("    FcArr *t3 = (b_1).items_; /* borrowed: nothing in the loop writes `b` */", 0, 9, &mut out);
        fused("    FcArr *t9 = txs_1; /* fused: no temporary arrays */", 0, 13, &mut out);
        stage("    /* chain stage: t5 of chain 2 */", 0, 13, &mut out);
        stage("    /* reuse candidate: t6 of reuse 0 */", 0, 14, &mut out);
        reuse("    FcArr *t7 = xs_0; /* reuse: a new array t8 only when shared or a view */", 0, 15, &mut out);
        let got: Vec<_> = out.iter().map(|o| (o.kind, o.call.as_str(), o.target.as_deref(), o.operand.as_str(), o.snapshot)).collect();
        assert_eq!(got, vec![
            (OpKind::Retain, "fc_arr_retain", Some("t1"), "xs_0", true),
            (OpKind::Release, "fc_arr_release", None, "t1", false),
            (OpKind::Release, "Bag_rel", None, "b_2", false),
            (OpKind::Create, "fc_str_new", None, "x", false),
            (OpKind::CopyIfShared, "fc_arr_unique", None, "&(xs_0)", false),
            (OpKind::Move, "FC_MOVE", Some("t6"), "name_3", false),
            (OpKind::Borrow, "", Some("t3"), "(b_1).items_", false),
            (OpKind::Fused, "", Some("t9"), "txs_1", false),
            (OpKind::Stage, "", Some("t5"), "chain 2", false),
            (OpKind::Stage, "", Some("t6"), "reuse 0", false),
            (OpKind::Reuse, "t8", Some("t7"), "xs_0", false),
        ]);
    }
}
