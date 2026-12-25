//! The program's declared types in the typed program: records, sum types
//! and the sum types function types are lowered to.
use super::Ty;
use fastc_syntax::ast::Layout;

/// A record is a type with one variant, named like the type; a sum type
/// has one or more. The variant index is the tag.
#[derive(Clone, Debug)]
pub struct HType {
    /// As written in the source: what diagnostics and printing show.
    pub name: String,
    /// The C identifier stem, unique across modules.
    pub c: String,
    pub sum: bool,
    pub variants: Vec<HVariant>,
    pub drop: bool,
    /// `Secret[T]` or a type containing one: zeroized on drop and tracked in the
    /// runtime secret heap registry.
    pub secret: bool,
    /// Prints as its name alone: the sum type a function type is lowered
    /// to (ADR 0008), whose variants are the program's lambdas, and a type
    /// declared `opaque` (ADR 0062).
    pub opaque: bool,
    /// The sum type a function type is lowered to (ADR 0008). Its values
    /// are only made by the lowering, so a match covering every variant
    /// can't see any other tag.
    pub function: bool,
    /// With `function`, for a type with enough variants that the C
    /// compiler would dispatch through a jump table: its entry functions.
    /// Code generation may store a value's entry in it and call through
    /// that (`emit_c::dispatch`).
    pub entries: Option<Entries>,
    /// A generic type's declaration, whose fields mention its type
    /// parameters: only its copies are compiled (ADR 0058).
    pub template: bool,
    /// The generic type this is a copy of, for its type arguments.
    pub copy_of: Option<usize>,
    /// The type arguments this copy was made for, `[int]` for `Page[int]`.
    pub args: Vec<Ty>,
    /// A record whose type asks for a layout (ADR 0069).
    pub layout: Option<RecordLayout>,
    /// The C function, in its module's shim, that writes the value's text
    /// where the formatter would write its fields: `Uuid`'s canonical
    /// text (ADR 0100). Its type's JSON is that text too.
    pub show: Option<String>,
    /// Ordered by its fields in order, for `<` and sorting: `Uuid`, whose
    /// halves give its bytes' order (ADR 0100).
    pub ordered: bool,
}

/// A function value type's entry functions (`HType::entries`).
#[derive(Clone, Debug)]
pub struct Entries {
    /// The type's dispatch function.
    pub dispatch: usize,
    /// Per variant, in variant order: a function taking the dispatch's
    /// parameters that runs that variant's body alone.
    pub fns: Vec<usize>,
}

/// A layout record's bytes (ADR 0069), as the checker computes them; the
/// generated C asserts the C compiler agrees.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordLayout {
    pub kind: Layout,
    pub size: usize,
    pub align: usize,
    /// Each field's offset and size, in declaration order.
    pub fields: Vec<(usize, usize)>,
}

/// The byte order of `read_le`, `write_be` and the rest (ADR 0069).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ByteOrder {
    Le,
    Be,
}

#[derive(Clone, Debug)]
pub struct HVariant {
    pub name: String,
    /// The C identifier stem, unique across modules.
    pub c: String,
    pub fields: Vec<(String, Ty)>,
}

impl HType {
    /// A record's fields.
    pub fn fields(&self) -> &[(String, Ty)] {
        &self.variants[0].fields
    }
}
