//! What the C generator writes for a program, a part at a time, for the
//! self-hosted generator's parity dump (ADR 0097). Not a public API: the
//! example `emit_dump` is its only caller.

use super::*;

/// The program's C types, descriptors, helpers and prototypes, as
/// `emit_partition` makes them when its functions' bodies name no type of
/// their own: each signature's types are named first, in order, then those
/// of each function's locals.
pub fn types(prog: &HProgram) -> String {
    let mut g = Gen::new(prog, "", EmitOptions::default(), false, &[]);
    g.resumable = fastc_check::suspension::lowering(prog, false).iter().map(Option::is_some).collect();
    g.entry_types = dispatch::entry_types(prog, &g.resumable, &HashMap::new());
    let mut protos = String::new();
    let compiled: Vec<&HFn> = prog.fns.iter().filter(|f| !f.is_generic()).collect();
    for f in &compiled {
        let _ = writeln!(protos, "static __attribute__((unused)) {};", g.signature(f));
    }
    for l in compiled.iter().flat_map(|f| &f.locals) {
        if !matches!(l.ty, Ty::Unit | Ty::Block(_) | Ty::Fn(..) | Ty::Fail(..) | Ty::Param(_) | Ty::Error) {
            g.desc(&l.ty);
        }
    }
    let types = format!("{}{}", extern_call::handle_defs(prog), g.types());
    format!("{types}{}\n{protos}", g.statics)
}
