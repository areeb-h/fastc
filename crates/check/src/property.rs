//! The types a property's parameter can have (ADR 0101 section 2): values
//! made of numbers, `bool`, `str`, arrays, tuples, maps, optionals,
//! records and sums. A function, a handle, a memory block, or a sealed or
//! opaque type (`Secret[T]` among them) is refused where it is written.
use super::*;
use crate::generic::subst;

impl Checker<'_> {
    /// Refuses `t`, a parameter's type written at `span`, when part of it
    /// can't be generated; true when it can.
    pub(crate) fn generated(&mut self, t: &Ty, span: Span) -> bool {
        match self.ungenerated(t, &mut Vec::new(), None) {
            Some((message, help)) => {
                self.err(span, message, help);
                false
            }
            None => true,
        }
    }

    /// Why part of `t` can't be generated, and what to take instead.
    /// `outer` is the record or sum written that holds `t`, named when a
    /// handle inside it is refused (`sqlite.Db` holds a connection).
    fn ungenerated(&self, t: &Ty, seen: &mut Vec<usize>, outer: Option<&str>) -> Option<(String, String)> {
        match t {
            Ty::Array(x) | Ty::Opt(x) => self.ungenerated(x, seen, outer),
            Ty::Map(k, v) => self.ungenerated(k, seen, outer).or_else(|| self.ungenerated(v, seen, outer)),
            Ty::Tuple(ts) => ts.iter().find_map(|x| self.ungenerated(x, seen, outer)),
            Ty::Fn(..) => Some(("a function can't be generated, so a property can't take one".into(),
                "take what would choose the function, like a sum type naming each one".into())),
            Ty::Handle(r) => {
                let what = match outer {
                    Some(name) => format!("`{name}` holds a handle"),
                    None => format!("`{}` is a handle", self.handle_name(r.id)),
                };
                Some((format!("{what} to something outside the program, so a property can't generate one"),
                    "make it in the test's body, and take what it is made from as the parameter".into()))
            }
            Ty::Block(_) => Some(("a memory block is allocated by the program, so a property can't generate one".into(),
                "allocate it in the test's body, and take its size or contents as the parameter".into())),
            Ty::Record(r) | Ty::Sum(r) => {
                let name = &self.types[r.id].name;
                let access = self.type_access.get(r.id);
                for (marked, word) in [(access.and_then(|a| a.sealed), "sealed"), (access.and_then(|a| a.opaque), "opaque")] {
                    if marked.is_some() {
                        return Some((format!("`{name}` is {word}: its module makes its values, so a property can't generate them"),
                            "take what it is made from as the parameter, and make it in the test's body".into()));
                    }
                }
                // The sum type a function type is lowered to (ADR 0008).
                if self.types[r.id].opaque {
                    return self.ungenerated(&Ty::Fn(Vec::new(), Box::new(Ty::Unit)), seen, outer);
                }
                if seen.contains(&r.id) {
                    return None;
                }
                seen.push(r.id);
                let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
                let fields: Vec<Ty> = self.types[r.id].variants.iter().flat_map(|v| v.fields.iter().map(|(_, ft)| subst(ft, &binding))).collect();
                let outer = Some(outer.unwrap_or(name));
                fields.iter().find_map(|ft| self.ungenerated(ft, seen, outer))
            }
            _ => None,
        }
    }

    fn handle_name(&self, id: usize) -> String {
        self.handles.get(id).map_or_else(|| "this".into(), |h| h.name.clone())
    }
}
