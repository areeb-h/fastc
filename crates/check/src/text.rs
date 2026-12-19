//! The string methods of ADR 0010, in one table: each one's receiver,
//! argument types and result. Code generation shapes each call by its
//! result alone, so adding a method is a row here and a runtime function.

use super::*;

impl Checker<'_> {
    /// `name` as a text method on a `recv`: its op, argument types and
    /// result type.
    pub(crate) fn text_method(&self, recv: &Ty, name: &str) -> Option<(TextOp, Vec<Ty>, Ty)> {
        if matches!(recv, Ty::Array(e) if **e == Ty::Fixed(Fixed::Byte)) && name == "to_str" {
            let invalid = self.user_ty(self.type_ids["InvalidUtf8"]);
            return Some((TextOp::ToStr, vec![], Ty::Fail(Box::new(Ty::Str), vec![invalid])));
        }
        text_signature(recv, name)
    }
}

pub fn text_signature(recv: &Ty, name: &str) -> Option<(TextOp, Vec<Ty>, Ty)> {
        use TextOp::*;
        let (s, int, byte) = (|| Ty::Str, || Ty::Int, || Ty::Fixed(Fixed::Byte));
        let opt = |t: Ty| Ty::Opt(Box::new(t));
        let arr = |t: Ty| Ty::Array(Box::new(t));
        let row = match (recv, name) {
            (Ty::Str, _) => match name {
                "count" => (Count, vec![], int()),
                "byte_count" => (ByteCount, vec![], int()),
                "byte_at" => (ByteAt, vec![int()], byte()),
                "find" => (FindFrom, vec![s()], opt(int())),
                "find_from" => (FindFrom, vec![s(), int()], opt(int())),
                "find_last" => (FindLast, vec![s()], opt(int())),
                "contains" => (Contains, vec![s()], Ty::Bool),
                "starts_with" => (StartsWith, vec![s()], Ty::Bool),
                "ends_with" => (EndsWith, vec![s()], Ty::Bool),
                "strip_prefix" => (StripPrefix, vec![s()], opt(s())),
                "strip_suffix" => (StripSuffix, vec![s()], opt(s())),
                "split" => (Split, vec![s()], arr(s())),
                "split_once" => (SplitOnce, vec![s()], opt(Ty::Tuple(vec![s(), s()]))),
                "lines" => (Lines, vec![], arr(s())),
                "words" => (Words, vec![], arr(s())),
                "chars" => (Chars, vec![], arr(s())),
                "trim" => (Trim, vec![], s()),
                "trim_start" => (TrimStart, vec![], s()),
                "trim_end" => (TrimEnd, vec![], s()),
                "lower" => (Lower, vec![], s()),
                "upper" => (Upper, vec![], s()),
                "ascii_lower" => (AsciiLower, vec![], s()),
                "ascii_upper" => (AsciiUpper, vec![], s()),
                "replace" => (Replace, vec![s(), s()], s()),
                "repeat" => (Repeat, vec![int()], s()),
                "bytes" => (Bytes, vec![], arr(byte())),
                "to_int" => (ToInt, vec![], opt(int())),
                "to_float" => (ToFloat, vec![], opt(Ty::Float)),
                _ => return None,
            },
            (Ty::Array(e), "join") if **e == s() => (Join, vec![s()], s()),
            _ => return None,
        };
        Some(row)
    }

impl Checker<'_> {
    /// A call of a text method: checks its arguments against the table.
    pub(crate) fn text_call(&mut self, cx: &mut FnCx, r: HExpr, name: &str, args: &[Expr], span: Span) -> Option<(HExprKind, Ty)> {
        let (op, params, ret) = self.text_method(&r.ty, name)?;
        if args.len() != params.len() {
            let want = match params.len() {
                0 => "no arguments".to_string(),
                1 => "one argument".to_string(),
                n => format!("{n} arguments"),
            };
            self.err(span, format!("`.{name}()` takes {want}"), "");
            for a in args {
                self.expr(cx, a, None);
            }
            return Some((HExprKind::Int(0), Ty::Error));
        }
        let mut hargs = vec![r];
        for (i, (a, p)) in args.iter().zip(&params).enumerate() {
            hargs.push(self.arg_for(cx, a, p, || format!("argument {} of `.{name}()`", i + 1)));
        }
        if name == "find" {
            hargs.push(HExpr { kind: HExprKind::Int(0), ty: Ty::Int });
        }
        Some((HExprKind::Builtin(Builtin::Text(op), hargs), ret))
    }
}

/// Every text method's name on `t`, for "did you mean" and the list in
/// "has no method" errors.
pub(crate) fn text_methods(t: &Ty) -> &'static [&'static str] {
    match t {
        Ty::Str => &[
            "ascii_lower", "ascii_upper", "byte_at", "byte_count", "bytes", "chars", "contains", "count", "ends_with", "find", "find_from", "find_last", "lines", "lower", "push", "repeat", "replace", "split",
            "split_once", "starts_with", "strip_prefix", "strip_suffix", "to_float", "to_int", "trim", "trim_end", "trim_start", "upper", "words",
        ],
        _ => &[],
    }
}
