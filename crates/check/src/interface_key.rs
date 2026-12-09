//! Experimental semantic interface encoding. Not a native artifact cache key.
use crate::{hir::*, nominal_identities, function_exports, NominalIdentity};
use crate::effects::ExecutionEffects;
use fastc_syntax::module_loader::LoadedGraph;
use std::collections::BTreeSet;

struct Encoder<'a> {
    bytes: Vec<u8>,
    program: &'a HProgram,
    identities: Vec<NominalIdentity>,
    seen: BTreeSet<usize>,
}

impl Encoder<'_> {
    fn number(&mut self, n: usize) { self.bytes.extend_from_slice(&(n as u64).to_le_bytes()); }
    fn blob(&mut self, b: &[u8]) { self.number(b.len()); self.bytes.extend_from_slice(b); }
    fn tag(&mut self, b: u8) { self.bytes.push(b); }
    fn types(&mut self, ts: &[Ty]) -> Option<()> {
        self.number(ts.len());
        for t in ts { self.ty(t)?; }
        Some(())
    }
    fn ty(&mut self, t: &Ty) -> Option<()> {
        match t {
            Ty::Int => self.tag(b'i'),
            Ty::Float => self.tag(b'f'),
            Ty::Bool => self.tag(b'b'),
            Ty::Str => self.tag(b's'),
            Ty::Unit => self.tag(b'u'),
            Ty::Fixed(w) => { self.tag(b'w'); self.blob(w.name().as_bytes()); }
            Ty::Array(e) => { self.tag(b'a'); self.ty(e)?; }
            Ty::Opt(e) => { self.tag(b'o'); self.ty(e)?; }
            Ty::Map(k, v) => { self.tag(b'm'); self.ty(k)?; self.ty(v)?; }
            Ty::Tuple(ts) => { self.tag(b't'); self.types(ts)?; }
            Ty::Errs(ts) => { self.tag(b'e'); self.types(ts)?; }
            Ty::Fail(ok, es) => { self.tag(b'x'); self.ty(ok)?; self.types(es)?; }
            Ty::Record(r) | Ty::Sum(r) => {
                self.tag(if matches!(t, Ty::Record(_)) { b'r' } else { b'v' });
                match self.identities.get(r.id)?.clone() {
                    NominalIdentity::PreludeInvalidUtf8 => self.tag(0),
                    NominalIdentity::Source { path, name } => {
                        self.tag(1); self.blob(&path); self.blob(name.as_bytes());
                    }
                }
                self.tag(u8::from(r.drop));
                let fresh = self.seen.insert(r.id);
                self.tag(u8::from(fresh));
                if fresh {
                    let layout = self.program.types.get(r.id)?.clone();
                    self.tag(u8::from(layout.sum));
                    self.tag(u8::from(layout.drop));
                    self.number(layout.variants.len());
                    for (tag, v) in layout.variants.iter().enumerate() {
                        // Strip only the exact checker-generated prefix.
                        let prefix = format!("FCModuleVariant{}_{tag}_", layout.name);
                        let name = if r.id == 0 { v.name.as_str() } else { v.name.strip_prefix(&prefix)? };
                        self.blob(name.as_bytes());
                        self.number(v.fields.len());
                        for (name, ty) in &v.fields {
                            self.blob(name.as_bytes()); self.ty(ty)?;
                        }
                    }
                }
            }
            Ty::Fn(..) | Ty::Error => return None,
        }
        Some(())
    }
}

/// Exact bytes, not a hash. Preserves ordered error tags and field order.
/// Graph and HIR must originate from the same successful module check.
pub fn function_interface_key(graph: &LoadedGraph, program: &HProgram, module: usize,
    seeds: &[ExecutionEffects]) -> Option<Vec<u8>> {
    let exports = function_exports(graph, program, module, seeds)?;
    let identities = nominal_identities(graph);
    if identities.len() != program.types.len() { return None; }
    let mut e = Encoder { bytes: b"fastc-function-interface-v1".to_vec(), program,
        identities, seen: BTreeSet::new() };
    e.blob(graph.modules.get(module)?.path.as_os_str().as_encoded_bytes());
    e.number(exports.len());
    for f in exports {
        e.blob(f.name.as_bytes());
        e.types(&f.params)?;
        e.ty(&f.ret)?;
        e.tag(u8::from(f.errors.is_some()));
        if let Some(errors) = f.errors { e.types(&errors)?; }
        e.tag(u8::from(f.execution.may_suspend));
        e.tag(u8::from(f.execution.may_block));
    }
    Some(e.bytes)
}
