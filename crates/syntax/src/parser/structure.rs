//! Iterative structural verification before semantic checking.
use super::*;

enum Node<'a> {
    Expr(&'a Expr), Stmt(&'a Stmt), Block(&'a Block),
    Pat(&'a Pat), Ty(&'a TypeExpr),
}

pub(super) fn verify(program: &Program) -> Result<(), Span> {
    let mut work = Vec::new();
    for f in &program.fns {
        for p in &f.params { work.push((Node::Ty(&p.ty), 1)); }
        if let Some(t) = &f.ret { work.push((Node::Ty(t), 1)); }
        if let Some(e) = &f.fails { for t in &e.errs { work.push((Node::Ty(t), 1)); } }
        match &f.body {
            FnBody::Expr(e) => work.push((Node::Expr(e), 1)),
            FnBody::Block(b) => work.push((Node::Block(b), 1)),
            FnBody::Builtin(_) => {}
        }
    }
    for t in &program.types {
        match &t.body {
            TypeBody::Record(ps) => for p in ps { work.push((Node::Ty(&p.ty), 1)); },
            TypeBody::Sum(vs) => for v in vs { for p in &v.fields { work.push((Node::Ty(&p.ty), 1)); } },
            TypeBody::Interface(fs) => for f in fs {
                for t in f.params.iter().map(|p| &p.ty).chain(&f.ret).chain(f.fails.iter().flat_map(|x| &x.errs)) { work.push((Node::Ty(t), 1)); }
            },
        }
    }
    for d in &program.predicates {
        for p in &d.params { work.push((Node::Ty(&p.ty), 1)); }
        for p in &d.body { sql_part(p, &mut |n| work.push((n, 1))); }
    }
    let mut count = 0;
    while let Some((node, depth)) = work.pop() {
        count += 1;
        let span = match &node {
            Node::Expr(e) => e.span, Node::Stmt(s) => s.span, Node::Block(b) => b.span,
            Node::Pat(p) => p.span, Node::Ty(t) => t.span(),
        };
        if depth > 128 || count > 262_144 { return Err(span); }
        let mut push = |n| work.push((n, depth + 1));
        match node {
            Node::Block(b) => for s in &b.stmts { push(Node::Stmt(s)); },
            Node::Ty(t) => match t {
                TypeExpr::Name(..) | TypeExpr::Size(..) => {},
                TypeExpr::Array(t, _) | TypeExpr::Opt(t, _) => push(Node::Ty(t)),
                TypeExpr::Tuple(ts, _) | TypeExpr::Applied(_, ts, _) | TypeExpr::Union(ts, _) => for t in ts { push(Node::Ty(t)); },
                TypeExpr::Map(k,v,_) => { push(Node::Ty(k)); push(Node::Ty(v)); },
                TypeExpr::Fn(ps,r,es,_) => { for t in ps.iter().chain(es) { push(Node::Ty(t)); } if let Some(t)=r { push(Node::Ty(t)); } },
            },
            Node::Pat(p) => match &p.kind {
                PatKind::Variant { fields, .. } => for f in fields { if let Some(p)=&f.pat { push(Node::Pat(p)); } },
                PatKind::Or(ps) | PatKind::Tuple(ps) => for p in ps { push(Node::Pat(p)); },
                PatKind::Wild | PatKind::None | PatKind::Bind(_) | PatKind::Int(_) | PatKind::Byte(_) | PatKind::ByteRange { .. } | PatKind::Bool(_) | PatKind::Str(_) | PatKind::Range { .. } => {},
            },
            Node::Stmt(s) => match &s.kind {
                StmtKind::Set { value, .. } | StmtKind::Expr(value) | StmtKind::Fail(value) => push(Node::Expr(value)),
                StmtKind::Let { ty,value,.. } => { if let Some(t)=ty { push(Node::Ty(t)); } push(Node::Expr(value)); },
                StmtKind::Assign { target,value,.. } => { push(Node::Expr(target)); push(Node::Expr(value)); },
                StmtKind::If { cond,then,els } => { push(Node::Expr(cond)); push(Node::Block(then)); if let Some(e)=els { match e.as_ref() { Else::If(s)=>push(Node::Stmt(s)), Else::Block(b)=>push(Node::Block(b)) } } },
                StmtKind::While { cond,body } => { push(Node::Expr(cond)); push(Node::Block(body)); },
                StmtKind::For { pat,iter,body } => { push(Node::Pat(pat)); push(Node::Expr(iter)); push(Node::Block(body)); },
                StmtKind::Destructure { pat,value,.. } => { push(Node::Pat(pat)); push(Node::Expr(value)); },
                StmtKind::TupleAssign { target,value } => { push(Node::Expr(target)); push(Node::Expr(value)); },
                StmtKind::Return(e) => if let Some(e)=e { push(Node::Expr(e)); },
                StmtKind::IfLet { value,then,els,.. } => { push(Node::Expr(value)); push(Node::Block(then)); if let Some(b)=els { push(Node::Block(b)); } },
                StmtKind::Break | StmtKind::Continue => {},
                StmtKind::Region { body, .. } => push(Node::Block(body)),
            },
            Node::Expr(e) => match &e.kind {
                ExprKind::Int(_) | ExprKind::Byte(_) | ExprKind::Float(..) | ExprKind::Bool(_) | ExprKind::Name(_) | ExprKind::None | ExprKind::Error => {},
                ExprKind::Str(ps) => for p in ps { if let StrPart::Hole(e,_) = p { push(Node::Expr(e)); } },
                ExprKind::Sql { parts, .. } => for p in parts { sql_part(p, &mut push); },
                ExprKind::Array(es) | ExprKind::Tuple(es) | ExprKind::CaseRow { rows: es, .. } => for e in es { push(Node::Expr(e)); },
                ExprKind::Map(es) => for (k,v) in es { push(Node::Expr(k)); push(Node::Expr(v)); },
                ExprKind::Lambda { body,.. } | ExprKind::Unary(_,body) | ExprKind::Try(body) | ExprKind::Shown { value:body,.. } | ExprKind::Field { base:body,.. } => push(Node::Expr(body)),
                ExprKind::Binary(_,a,b) | ExprKind::Index(a,b) | ExprKind::Range { start:a,end:b,.. } => { push(Node::Expr(a)); push(Node::Expr(b)); },
                ExprKind::Call { args,.. } => for a in args { push(Node::Expr(&a.value)); },
                ExprKind::CallValue(f,args) => { push(Node::Expr(f)); for a in args { push(Node::Expr(&a.value)); } },
                ExprKind::Method { recv,args,named,.. } => { push(Node::Expr(recv)); for a in args { push(Node::Expr(a)); } for (_, _, a) in named { push(Node::Expr(a)); } },
                ExprKind::With { base,fields } => { push(Node::Expr(base)); for (_, _, v) in fields { push(Node::Expr(v)); } },
                ExprKind::Slice { base,start,end } => { push(Node::Expr(base)); if let Some(e)=start { push(Node::Expr(e)); }
                if let Some(e)=end { push(Node::Expr(e)); } },
                ExprKind::IfElse(a,b,c) => { push(Node::Expr(a)); push(Node::Expr(b)); push(Node::Expr(c)); },
                ExprKind::Match { scrut,arms } => { push(Node::Expr(scrut)); for a in arms { push(Node::Pat(&a.pat)); if let Some(e)=&a.guard { push(Node::Expr(e)); } match &a.body { ArmBody::Expr(e)=>push(Node::Expr(e)), ArmBody::Block(b)=>push(Node::Block(b)) } } },
                ExprKind::Catch { value,handler,.. } => { push(Node::Expr(value)); match handler.as_ref() { Handler::Value(e)=>push(Node::Expr(e)), Handler::Jump(s)=>push(Node::Stmt(s)), Handler::Block(b)=>push(Node::Block(b)) } },
                ExprKind::Transaction { handle,body,.. } => { push(Node::Expr(handle)); push(Node::Block(body)); },
            },
        }
    }
    Ok(())
}

#[test]
fn composed_chains_are_bounded() {
    let mut e = "x".to_string();
    for _ in 0..3 { e = format!("({e}){}", ".field".repeat(60)); }
    let (_, diagnostics) = parse(&format!("fn main() = {e}"));
    assert!(!diagnostics.is_empty());
}

/// A `sql` part's values: a `$` value, or a splice's arguments.
fn sql_part<'a>(p: &'a SqlPart, push: &mut impl FnMut(Node<'a>)) {
    match p {
        SqlPart::Value(e) => push(Node::Expr(e)),
        SqlPart::Splice { args, .. } => for a in args { push(Node::Expr(a)); },
        SqlPart::Text(..) => {}
    }
}
