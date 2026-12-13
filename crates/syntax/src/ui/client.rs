//! Browser code for client views, generated from the UI IR. Only a small,
//! checked subset of Fastc crosses into the browser: scalar state, integer
//! arithmetic with Fastc's floor division and overflow checks, comparisons,
//! boolean logic, conditionals and string interpolation. Anything else is
//! a compile-time diagnostic, never a silent approximation.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::ast::Execution;
use super::ir::*;
use super::schema::AttrKind;
use crate::ast::*;
use crate::diag::{Diagnostic, Span};

pub const RUNTIME_VERSION: &str = "fastc-ui-runtime-1";

/// Largest integer browser numbers hold exactly.
const SAFE: i128 = 9_007_199_254_740_991;

#[derive(Clone, Copy)]
enum Slot {
    State(usize),
    Const(usize),
    Derive(usize),
    Local,
}

#[derive(Clone)]
struct Env {
    names: BTreeMap<String, (Slot, Kind)>,
    derives: DeriveMode,
}

/// How derived values are reached: as locals `dN` inside the derive
/// function, from the precomputed array `d` in updates, or recomputed with
/// `D(s,c)` in handlers, after state they read may have changed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DeriveMode {
    Locals,
    Array,
    Recompute,
}

/// A JavaScript string literal, safe inside any script context.
pub fn js_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '<' => o.push_str("\\u003c"),
            '>' => o.push_str("\\u003e"),
            '&' => o.push_str("\\u0026"),
            '\u{2028}' => o.push_str("\\u2028"),
            '\u{2029}' => o.push_str("\\u2029"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

struct Gen<'a> {
    diags: &'a mut Vec<Diagnostic>,
}

impl Gen<'_> {
    fn err(&mut self, span: Span, msg: impl Into<String>, help: &str) -> Option<(String, Kind)> {
        if self.diags.len() < 128 {
            let d = Diagnostic::new(span, msg);
            self.diags.push(if help.is_empty() { d } else { d.help(help) });
        }
        None
    }

    fn name(&mut self, env: &Env, n: &str, span: Span) -> Option<(String, Kind)> {
        match env.names.get(n) {
            Some((Slot::State(i), k)) => Some((format!("s[{i}]"), *k)),
            Some((Slot::Const(i), k)) => Some((format!("c[{i}]"), *k)),
            Some((Slot::Derive(i), k)) => Some((match env.derives {
                DeriveMode::Locals => format!("d{i}"),
                DeriveMode::Array => format!("d[{i}]"),
                DeriveMode::Recompute => format!("D(s,c)[{i}]"),
            }, *k)),
            Some((Slot::Local, k)) => Some((format!("l_{n}"), *k)),
            None => self.err(span, format!("`{n}` is not available in browser code"), "browser code reads this view's state, derived values and scalar parameters"),
        }
    }

    fn expr(&mut self, env: &Env, e: &Expr) -> Option<(String, Kind)> {
        use BinOp::*;
        match &e.kind {
            ExprKind::Int(v) if v.abs() <= SAFE => Some((v.to_string(), Kind::Int)),
            ExprKind::Int(_) => self.err(e.span, "this integer is outside the range browser code represents exactly", "keep browser integers within ±9007199254740991"),
            ExprKind::Bool(b) => Some((b.to_string(), Kind::Bool)),
            ExprKind::Str(parts) => {
                let mut pieces = Vec::new();
                for p in parts {
                    match p {
                        StrPart::Lit(s) => pieces.push(js_str(s)),
                        StrPart::Hole(h, None) => {
                            let (x, k) = self.expr(env, h)?;
                            if !k.scalar() {
                                return self.err(h.span, "only int, bool and str values can be interpolated in browser code", "");
                            }
                            pieces.push(format!("$.s({x})"));
                        }
                        StrPart::Hole(h, Some(_)) => return self.err(h.span, "format specifications are not supported in browser code yet", "format the value on the server"),
                    }
                }
                if pieces.is_empty() {
                    pieces.push("\"\"".into());
                }
                Some((format!("({})", pieces.join("+")), Kind::Str))
            }
            ExprKind::Name(n) => self.name(env, n, e.span),
            ExprKind::Unary(UnOp::Neg, x) => {
                let (x, k) = self.expr(env, x)?;
                if k != Kind::Int {
                    return self.err(e.span, "browser code negates integers only", "");
                }
                Some((format!("$.i(-({x}))"), Kind::Int))
            }
            ExprKind::Unary(UnOp::Not, x) => {
                let (x, k) = self.expr(env, x)?;
                if k != Kind::Bool {
                    return self.err(e.span, "`not` needs a bool", "");
                }
                Some((format!("(!{x})"), Kind::Bool))
            }
            ExprKind::Binary(op, a, b) => {
                let (x, ka) = self.expr(env, a)?;
                let (y, kb) = self.expr(env, b)?;
                match op {
                    Add | Sub | Mul if ka == Kind::Int && kb == Kind::Int => Some((format!("$.i({x}{}{y})", op.text()), Kind::Int)),
                    IntDiv if ka == Kind::Int && kb == Kind::Int => Some((format!("$.fd({x},{y})"), Kind::Int)),
                    Mod if ka == Kind::Int && kb == Kind::Int => Some((format!("$.md({x},{y})"), Kind::Int)),
                    Eq | Ne if ka == kb && ka.scalar() => Some((format!("({x}{}{y})", if *op == Eq { "===" } else { "!==" }), Kind::Bool)),
                    Lt | Le | Gt | Ge if ka == Kind::Int && kb == Kind::Int => Some((format!("({x}{}{y})", op.text()), Kind::Bool)),
                    And | Or if ka == Kind::Bool && kb == Kind::Bool => Some((format!("({x}{}{y})", if *op == And { "&&" } else { "||" }), Kind::Bool)),
                    _ => self.err(e.span, format!("`{}` on {} and {} is not supported in browser code", op.text(), ka.name(), kb.name()),
                        "browser code supports integer + - * // %, comparisons, `and`/`or`/`not` and string interpolation"),
                }
            }
            ExprKind::IfElse(c, a, b) => {
                let (c, kc) = self.expr(env, c)?;
                let (x, ka) = self.expr(env, a)?;
                let (y, kb) = self.expr(env, b)?;
                if kc != Kind::Bool || ka != kb {
                    return self.err(e.span, "`if … then … else …` needs a bool condition and branches of one type", "");
                }
                Some((format!("({c}?{x}:{y})"), ka))
            }
            _ => self.err(e.span, "this expression is not supported in browser code yet",
                "browser code supports state, scalar parameters, literals, arithmetic, comparisons, conditionals and interpolation; compute other values on the server"),
        }
    }

    fn stmts(&mut self, env: &mut Env, b: &Block, out: &mut String) -> Option<()> {
        for s in &b.stmts {
            match &s.kind {
                StmtKind::Assign { target: Expr { kind: ExprKind::Name(n), span }, op, value } => {
                    let Some((Slot::State(i), k)) = env.names.get(n).copied() else {
                        self.err(*span, format!("handlers can assign state only; `{n}` is not state"), "");
                        return None;
                    };
                    let (v, kv) = self.expr(env, value)?;
                    match op {
                        None if kv == k => {
                            let _ = write!(out, "s[{i}]={v};");
                        }
                        Some(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul)) if k == Kind::Int && kv == Kind::Int => {
                            let _ = write!(out, "s[{i}]=$.i(s[{i}]{}{v});", op.text());
                        }
                        _ => {
                            self.err(s.span, format!("this assignment to {} state `{n}` is not supported in browser code", k.name()), "");
                            return None;
                        }
                    }
                }
                StmtKind::Set { name, name_span, value } => {
                    let (v, kv) = self.expr(env, value)?;
                    match env.names.get(name).copied() {
                        Some((Slot::State(i), k)) if k == kv => {
                            let _ = write!(out, "s[{i}]={v};");
                        }
                        Some((Slot::State(_), k)) => {
                            self.err(value.span, format!("state `{name}` is {}, not {}", k.name(), kv.name()), "");
                            return None;
                        }
                        Some(_) => {
                            self.err(*name_span, format!("`{name}` can't be reassigned in a handler"), "only state changes in handlers");
                            return None;
                        }
                        None => {
                            if !kv.scalar() {
                                self.err(value.span, "local values in handlers must be int, bool or str", "");
                                return None;
                            }
                            let _ = write!(out, "const l_{name}={v};");
                            env.names.insert(name.clone(), (Slot::Local, kv));
                        }
                    }
                }
                StmtKind::If { cond, then, els } => {
                    let (c, k) = self.expr(env, cond)?;
                    if k != Kind::Bool {
                        self.err(cond.span, "a condition must be a bool", "");
                        return None;
                    }
                    let _ = write!(out, "if({c}){{");
                    self.stmts(&mut env.clone(), then, out)?;
                    out.push('}');
                    match els.as_deref() {
                        Some(Else::Block(b)) => {
                            out.push_str("else{");
                            self.stmts(&mut env.clone(), b, out)?;
                            out.push('}');
                        }
                        Some(Else::If(s)) => {
                            out.push_str("else{");
                            self.stmts(&mut env.clone(), &Block { stmts: vec![s.clone()], span: s.span }, out)?;
                            out.push('}');
                        }
                        None => {}
                    }
                }
                _ => {
                    self.err(s.span, "this statement is not supported in a browser handler yet",
                        "handlers assign state (`count += 1`, `name = \"\"`), bind local values and use `if`");
                    return None;
                }
            }
        }
        Some(())
    }
}

fn mask_of(v: &ViewIr, reads: &std::collections::BTreeSet<String>, derive_masks: &BTreeMap<String, u32>) -> u32 {
    let mut m = 0u32;
    for r in reads {
        if let Some(i) = v.states.iter().position(|s| &s.name == r) {
            m |= 1 << i;
        }
        if let Some(dm) = derive_masks.get(r) {
            m |= dm;
        }
    }
    m
}

/// The browser definition of one client view, or diagnostics.
fn view_js(v: &ViewIr, g: &mut Gen) -> Option<String> {
    let start = g.diags.len();
    let mut env = Env { names: BTreeMap::new(), derives: DeriveMode::Locals };
    for (i, s) in v.states.iter().enumerate() {
        env.names.insert(s.name.clone(), (Slot::State(i), s.kind));
    }
    for (i, c) in v.consts.iter().enumerate() {
        env.names.insert(c.name.clone(), (Slot::Const(i), c.kind));
    }
    // Derived values recomputed in the browser, in declaration order.
    let mut derive_fn = String::from("(s,c)=>{");
    let mut derive_names = Vec::new();
    let mut derive_masks: BTreeMap<String, u32> = BTreeMap::new();
    for d in v.derives.iter().filter(|d| d.reactive) {
        let i = derive_names.len();
        if let Some((x, k)) = g.expr(&env, &d.value) {
            if !k.scalar() {
                g.err(d.span, format!("derived value `{}` must be an int, bool or str to update in the browser", d.name), "");
            }
            let _ = write!(derive_fn, "const d{i}={x};");
            env.names.insert(d.name.clone(), (Slot::Derive(i), k));
        }
        let m = mask_of(v, &d.reads, &derive_masks);
        derive_masks.insert(d.name.clone(), m);
        derive_names.push(format!("d{i}"));
    }
    let _ = write!(derive_fn, "return [{}]}}", derive_names.join(","));
    env.derives = DeriveMode::Recompute;
    let mut handlers = Vec::new();
    for h in &v.handlers {
        let body = match &h.body {
            HandlerBody::Stmts(b) => {
                let mut out = String::new();
                let mut local = env.clone();
                if g.stmts(&mut local, b, &mut out).is_none() {
                    continue;
                }
                out
            }
            HandlerBody::Bind { state, prop } => {
                let Some((Slot::State(i), _)) = env.names.get(state).copied() else { continue };
                format!("s[{i}]=ev.currentTarget.{prop};")
            }
        };
        handlers.push(format!("{{e:{},v:{},f:(s,c,D,ev)=>{{{body}}}}}", h.marker, js_str(h.event)));
    }
    let mut targets = Vec::new();
    // Updates read derived values from the array computed once per update.
    let env_t = Env { derives: DeriveMode::Array, ..env.clone() };
    for t in &v.targets {
        let mask = mask_of(v, &t.reads, &derive_masks);
        let (kind, name, value) = match &t.action {
            TargetAction::Text(pieces) => {
                let mut parts = Vec::new();
                for p in pieces {
                    match p {
                        TextPiece::Lit(s) => parts.push(js_str(s)),
                        TextPiece::Expr(e) => match g.expr(&env_t, e) {
                            Some((x, k)) if k.scalar() => parts.push(format!("$.s({x})")),
                            Some(_) => {
                                g.err(e.span, "only int, bool and str values can be displayed by browser updates", "");
                            }
                            None => {}
                        },
                    }
                }
                ("t", String::new(), if parts.is_empty() { "\"\"".into() } else { parts.join("+") })
            }
            TargetAction::Attr { name, kind, value } => match (kind, g.expr(&env_t, value)) {
                (AttrKind::Flag, Some((x, Kind::Bool))) => ("f", name.clone(), x),
                (AttrKind::Text | AttrKind::Enum(_), Some((x, Kind::Str))) | (AttrKind::Int, Some((x, Kind::Int))) => ("a", name.clone(), format!("$.s({x})")),
                (_, Some((_, k))) => {
                    g.err(value.span, format!("`{name}` takes a {}, but this browser value is {}", kind.name(), k.name()), "");
                    continue;
                }
                (_, None) => continue,
            },
            TargetAction::Bind { prop, state } => {
                let Some((Slot::State(i), _)) = env.names.get(state).copied() else { continue };
                ("p", (*prop).to_string(), format!("s[{i}]"))
            }
        };
        targets.push(format!("{{e:{},m:{mask},k:\"{kind}\",n:{},f:(s,c,d)=>{value}}}", t.marker, js_str(&name)));
    }
    if g.diags.len() > start {
        return None;
    }
    let kinds = |ks: Vec<Kind>| ks.iter().map(|k| js_str(k.name())).collect::<Vec<_>>().join(",");
    Some(format!(
        "{}:{{s:[{}],c:[{}],d:{derive_fn},h:[{}],t:[{}]}}",
        js_str(&v.name),
        kinds(v.states.iter().map(|s| s.kind).collect()),
        kinds(v.consts.iter().map(|c| c.kind).collect()),
        handlers.join(","),
        targets.join(",")
    ))
}

const RUNTIME: &str = r#"const $={
i(n){if(!Number.isSafeInteger(n))throw new RangeError("fastc: integer outside the browser-safe range");return n},
fd(a,b){if(b===0)throw new RangeError("fastc: division by zero");return $.i(Math.floor(a/b))},
md(a,b){if(b===0)throw new RangeError("fastc: division by zero");const r=a%b;return r!==0&&(r<0)!==(b<0)?r+b:r},
s(v){return typeof v==="string"?v:String(v)},
dec(k,v){if(v===null)throw new Error("fastc: missing view data");if(k==="int"){const n=Number(v);if(!/^-?[0-9]+$/.test(v)||!Number.isSafeInteger(n))throw new RangeError("fastc: integer outside the browser-safe range");return n}if(k==="bool"){if(v!=="true"&&v!=="false")throw new Error("fastc: invalid bool");return v==="true"}return v}};
function mount(root){const def=V[root.getAttribute("data-fc-view")];if(!def||root.__fastc)return;root.__fastc=true;
let s,c;try{s=def.s.map((k,i)=>$.dec(k,root.getAttribute("data-fc-s"+i)));c=def.c.map((k,i)=>$.dec(k,root.getAttribute("data-fc-c"+i)))}catch(x){console.error(x);return}
const own=e=>e.closest("[data-fc-view]")===root;const els=new Map();
for(const e of [root,...root.querySelectorAll("[data-fc-x]")])if(e.hasAttribute("data-fc-x")&&own(e))els.set(Number(e.getAttribute("data-fc-x")),e);
const apply=(e,t,v)=>{if(t.k==="t")e.textContent=v;else if(t.k==="a")e.setAttribute(t.n,v);else if(t.k==="f")e.toggleAttribute(t.n,v);else if(e[t.n]!==v)e[t.n]=v};
for(const h of def.h){const e=els.get(h.e);if(!e)continue;e.addEventListener(h.v,ev=>{if(h.v==="submit")ev.preventDefault();
const n=s.slice();let m=0,out=[];try{h.f(n,c,def.d,ev);for(let i=0;i<n.length;i++)if(n[i]!==s[i])m|=1<<i;if(!m)return;const d=def.d(n,c);for(const t of def.t)if(t.m&m){const x=els.get(t.e);if(x)out.push([x,t,t.f(n,c,d)])}}catch(x){console.error(x);return}
for(let i=0;i<n.length;i++)s[i]=n[i];for(const [x,t,v] of out)apply(x,t,v)})}
root.setAttribute("data-fc-mounted","")}
const start=()=>document.querySelectorAll("[data-fc-view]").forEach(mount);
if(document.readyState==="loading")document.addEventListener("DOMContentLoaded",start);else start();"#;

/// Check that every client view translates, reporting what can't.
pub fn check(m: &Module, diags: &mut Vec<Diagnostic>) {
    let mut g = Gen { diags };
    for v in m.views.iter().filter(|v| v.execution == Execution::Client) {
        let _ = view_js(v, &mut g);
    }
}

/// The browser module for a file's client views: deterministic for the
/// same source, `None` when no view runs in the browser.
pub fn javascript(m: &Module) -> Result<Option<String>, Vec<Diagnostic>> {
    let mut diags = Vec::new();
    let mut g = Gen { diags: &mut diags };
    let mut defs = Vec::new();
    for v in m.views.iter().filter(|v| v.execution == Execution::Client) {
        if let Some(d) = view_js(v, &mut g) {
            defs.push(d);
        }
    }
    if !diags.is_empty() {
        return Err(diags);
    }
    if defs.is_empty() {
        return Ok(None);
    }
    Ok(Some(format!(
        "/* Generated by the Fastc compiler ({RUNTIME_VERSION}); do not edit. */\n\"use strict\";(()=>{{\nconst V={{{}}};\n{RUNTIME}\n}})();\n",
        defs.join(",\n")
    )))
}
