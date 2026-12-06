//! Name resolution and type checking: AST -> typed HIR.
//!
//! Rules enforced here (design.md §2–§4):
//!   - `x = v` declares, or assigns to a `mut` binding; assigning to an
//!     immutable binding is an error (no accidental shadowing)
//!   - unused bindings are errors (`_name` opts out)
//!   - conditions must be bool (no truthiness); no implicit int/float mixing
//!   - top-level functions resolve in any order
//!
//! Diagnostics name the fix; suggestions are within one edit or from a table
//! of other languages' spellings, never a guess.

pub mod hir;

mod call;
mod expr;
mod matching;
mod record;
mod stmt;
mod types;

use std::collections::HashMap;

use fastc_syntax::ast::{self, BinOp, Expr, ExprKind, FnBody, Stmt, StmtKind, StrPart, TypeExpr, UnOp};
use fastc_syntax::diag::near_match;
use fastc_syntax::{Diagnostic, SourceFile, Span};
use hir::*;
use stmt::block_returns;

pub fn check(prog: &ast::Program, file: &SourceFile) -> Result<HProgram, Vec<Diagnostic>> {
    let mut c = Checker {
        file,
        sigs: Vec::new(),
        fn_index: HashMap::new(),
        type_ids: HashMap::new(),
        ctors: HashMap::new(),
        type_names: Vec::new(),
        type_drop: Vec::new(),
        type_sum: Vec::new(),
        types: Vec::new(),
        diags: Vec::new(),
    };
    c.collect_types(prog);
    c.collect(prog);
    let mut fns = Vec::new();
    for (i, f) in prog.fns.iter().enumerate() {
        if c.fn_index.get(&f.name) == Some(&i) {
            fns.push(c.function(f, i));
        } else {
            // duplicate: already reported; keep indices aligned
            fns.push(HFn { name: f.name.clone(), params: vec![], ret: Ty::Unit, locals: vec![], body: HBlock::default(), line: 0 });
        }
    }
    let main = match c.fn_index.get("main") {
        Some(&i) => {
            let sig = &c.sigs[i];
            if !sig.params.is_empty() {
                c.err(prog.fns[i].name_span, "`main` can't take parameters yet", "command-line arguments as `main` parameters come in milestone 2");
            } else if sig.ret != Ty::Unit {
                c.err(prog.fns[i].name_span, "`main` must not return a value", "remove `-> …` from `fn main()`");
            }
            i
        }
        None => {
            c.err(Span::new(0, 0), "this program has no `fn main()`", "add `fn main() { … }`: it's where the program starts");
            0
        }
    };
    if c.diags.is_empty() {
        Ok(HProgram { fns, types: c.types, main })
    } else {
        c.diags.sort_by_key(|d| d.span.start);
        Err(c.diags)
    }
}

struct Sig {
    params: Vec<(String, Ty)>,
    ret: Ty,
}

struct Checker<'a> {
    file: &'a SourceFile,
    sigs: Vec<Sig>,
    fn_index: HashMap<String, usize>,
    /// Type name -> index into `types`.
    type_ids: HashMap<String, usize>,
    /// Constructor name (a record's name, or a variant's) -> (type, tag).
    ctors: HashMap<String, (usize, usize)>,
    // Known before `types` is filled, since field types refer to them.
    type_names: Vec<String>,
    type_drop: Vec<bool>,
    type_sum: Vec<bool>,
    types: Vec<HType>,
    diags: Vec<Diagnostic>,
}

struct LocalInfo {
    name: String,
    ty: Ty,
    kind: LocalKind,
    mutable: bool,
    used: bool,
    span: Span,
}

struct FnCx {
    locals: Vec<LocalInfo>,
    scopes: Vec<Vec<LocalId>>,
    ret: Ty,
    loops: usize,
}

const BUILTIN_TYPES: [&str; 4] = ["int", "float", "bool", "str"];

impl<'a> Checker<'a> {
    fn err(&mut self, span: Span, msg: impl Into<String>, help: impl Into<String>) {
        self.diags.push(Diagnostic::new(span, msg).help(help));
    }

    fn line(&self, span: Span) -> usize {
        self.file.line_of(span.start)
    }

    // ------------------------------------------------------------ declarations

    fn collect(&mut self, prog: &ast::Program) {
        for (i, f) in prog.fns.iter().enumerate() {
            let params = f.params.iter().map(|p| (p.name.clone(), self.resolve_type(&p.ty))).collect();
            let ret = f.ret.as_ref().map(|t| self.resolve_type(t)).unwrap_or(Ty::Unit);
            self.sigs.push(Sig { params, ret });
            if self.fn_index.contains_key(&f.name) {
                self.err(f.name_span, format!("`{}` is declared twice", f.name), "rename one of them");
            } else {
                self.fn_index.insert(f.name.clone(), i);
            }
            let mut seen = Vec::new();
            for p in &f.params {
                if seen.contains(&p.name) {
                    self.err(p.span, format!("parameter `{}` appears twice", p.name), "");
                }
                seen.push(p.name.clone());
            }
        }
    }

    fn resolve_type(&mut self, t: &TypeExpr) -> Ty {
        match t {
            TypeExpr::Array(inner, _) => Ty::Array(Box::new(self.resolve_type(inner))),
            TypeExpr::Name(name, span) => match name.as_str() {
                "int" => Ty::Int,
                "float" => Ty::Float,
                "bool" => Ty::Bool,
                "str" => Ty::Str,
                other if self.type_ids.contains_key(other) => self.user_ty(self.type_ids[other]),
                other => {
                    let help = match other {
                        "string" | "String" => "the string type is `str`".to_string(),
                        "number" => "fastc has `int` and `float`".to_string(),
                        "integer" | "i64" | "i32" | "isize" | "usize" | "long" | "u64" | "u32" => "use `int` (exact-width integers come with C interop)".to_string(),
                        "double" | "f64" | "f32" => "use `float`".to_string(),
                        "boolean" | "Bool" => "use `bool`".to_string(),
                        "void" | "None" | "unit" | "Unit" | "()" => "leave out `-> …` for a function that returns nothing".to_string(),
                        "Array" | "Vec" | "list" | "List" => "arrays are written `[T]`, like `[int]`".to_string(),
                        _ if self.ctors.contains_key(other) => {
                            let (id, _) = self.ctors[other];
                            format!("`{other}` is a variant of `{}`; use that type", self.type_names[id])
                        }
                        _ => near_match(other, BUILTIN_TYPES.iter().copied().chain(self.type_names.iter().map(|s| s.as_str())))
                            .map(|m| format!("did you mean `{m}`?"))
                            .unwrap_or_default(),
                    };
                    self.err(*span, format!("unknown type `{other}`"), help);
                    Ty::Error
                }
            },
        }
    }

    // ------------------------------------------------------------ functions

    fn function(&mut self, f: &ast::FnDecl, index: usize) -> HFn {
        let ret = self.sigs[index].ret.clone();
        let mut cx = FnCx { locals: Vec::new(), scopes: vec![Vec::new()], ret: ret.clone(), loops: 0 };
        let mut params = Vec::new();
        for (p, (_, ty)) in f.params.iter().zip(self.sigs[index].params.clone()) {
            let id = self.declare(&mut cx, &p.name, p.span, ty, LocalKind::Param, false);
            params.push(id);
        }
        let body = match &f.body {
            FnBody::Expr(e) => {
                let v = self.expr(&mut cx, e, Some(&ret));
                self.expect_ty(&v.ty, &ret, e.span, || format!("`{}` should return {}", f.name, ret.name()));
                HBlock { stmts: vec![], tail: Some(v), end_line: self.line(e.span) }
            }
            FnBody::Block(b) => {
                let n = b.stmts.len();
                let mut stmts = Vec::new();
                let mut tail = None;
                for (i, s) in b.stmts.iter().enumerate() {
                    if i + 1 == n && ret != Ty::Unit {
                        if let StmtKind::Expr(e) = &s.kind {
                            let v = self.expr(&mut cx, e, Some(&ret));
                            self.expect_ty(&v.ty, &ret, e.span, || format!("`{}` should return {}", f.name, ret.name()));
                            tail = Some(v);
                            continue;
                        }
                    }
                    if let Some(st) = self.stmt(&mut cx, s) {
                        stmts.push(st);
                    }
                }
                if ret != Ty::Unit && tail.is_none() && !ret.has_error() && !block_returns(&b.stmts) {
                    let end = Span::new(b.span.end as usize - 1, b.span.end as usize);
                    self.err(
                        end,
                        format!("`{}` must end with a value of type {}", f.name, ret.name()),
                        format!("make the last line an expression of type {}, or `return` one", ret.name()),
                    );
                }
                HBlock { stmts, tail, end_line: self.line(Span::new(b.span.end as usize - 1, b.span.end as usize)) }
            }
        };
        self.pop_scope(&mut cx);
        let locals = cx.locals.into_iter().map(|l| Local { name: l.name, ty: l.ty, kind: l.kind, mutable: l.mutable }).collect();
        HFn { name: f.name.clone(), params, ret, locals, body, line: self.line(f.span) }
    }

    fn declare(&mut self, cx: &mut FnCx, name: &str, span: Span, ty: Ty, kind: LocalKind, mutable: bool) -> LocalId {
        let id = cx.locals.len();
        cx.locals.push(LocalInfo { name: name.to_string(), ty, kind, mutable, used: false, span });
        cx.scopes.last_mut().unwrap().push(id);
        id
    }

    fn lookup(&self, cx: &FnCx, name: &str) -> Option<LocalId> {
        cx.scopes.iter().rev().flat_map(|s| s.iter().rev()).copied().find(|&id| cx.locals[id].name == name)
    }

    fn pop_scope(&mut self, cx: &mut FnCx) {
        let scope = cx.scopes.pop().unwrap_or_default();
        for id in scope {
            let l = &cx.locals[id];
            if !l.used && !l.name.starts_with('_') && l.kind != LocalKind::Param {
                let (span, name) = (l.span, l.name.clone());
                let help = if l.kind == LocalKind::Pattern {
                    "leave it out of the pattern, or write `_` in its place".to_string()
                } else {
                    format!("remove it, or rename it to `_{name}` to keep it")
                };
                self.err(span, format!("`{name}` is never used"), help);
            }
        }
    }
}
