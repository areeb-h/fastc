//! The C boundary in the typed program: `extern` declarations and how
//! their types cross into C.
use super::Ty;

/// A C function or constant declared in an `extern` block. A function has
/// no fastc body: calls go to the header's own prototype.
#[derive(Clone, Debug)]
pub struct HExtern {
    /// The C name, also the name fastc code calls it by.
    pub name: String,
    pub header: String,
    pub params: Vec<CType>,
    /// None for a C function returning `void`.
    pub ret: Option<CType>,
    /// A `const`: used without parentheses, with no parameters.
    pub konst: bool,
    /// The declaration's source file and line, for diagnostics when the
    /// header disagrees with it.
    pub path: String,
    pub line: usize,
}

/// A type at the C boundary: how C spells it, and what fastc sees.
#[derive(Clone, Debug, PartialEq)]
pub struct CType {
    /// `int`, `size_t`, `const char *`, `sqlite3 *`. For a buffer, the
    /// pointer; its `size_t` length follows it in C.
    pub c: String,
    /// The fastc type: `i32` for `c_int`, `str` for a `cstr` argument,
    /// `[byte]` (or `[byte]?`) for a `cstr` result, `Db` or `Db?` for a
    /// handle.
    pub ty: Ty,
    pub kind: CKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CKind {
    Scalar,
    /// A NUL-terminated string: borrowed as an argument, copied as a result.
    Cstr,
    /// `[byte]`: a pointer and a length, read during the call.
    Bytes,
    /// `mut [byte]`: the same, and C may write to it.
    BytesMut,
    /// A handle, passed as what it holds or taken from a result.
    Handle,
    /// `out Db`: C stores a handle through the pointer; an extra result.
    Out,
}
