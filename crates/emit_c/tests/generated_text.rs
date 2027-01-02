//! Two properties of the generated C that the self-hosted generator's
//! comparison found missing (ADR 0097 section 44).
use fastc_emit_c::{emit_with_options, EmitOptions, FactUse};

fn compile(source: &str, options: EmitOptions) -> String {
    let (ast, errors) = fastc_syntax::parse(source);
    assert!(errors.is_empty(), "{errors:?}");
    let file = fastc_syntax::SourceFile::new("text.fc", source.to_owned());
    let program = fastc_check::check(&ast, &file).unwrap();
    emit_with_options(&program, "text.fc", options)
}

#[test]
fn a_last_use_inside_a_tuple_is_a_move() {
    let source = "fn pair(n: int) -> ([int], str) {\n    xs = [1, 2].repeat(n)\n    s = \"a\".repeat(n)\n    return (xs, s)\n}\nfn main() {\n    (xs, s) = pair(2)\n    print(xs, s)\n}\n";
    let c = compile(source, EmitOptions { ownership_move: FactUse::Proven, ..EmitOptions::default() });
    for moved in ["FC_MOVE(fc_arr_moved, xs_1,", "FC_MOVE(fc_str_moved, s_2,"] {
        assert!(c.contains(moved), "{moved}: {c}");
    }
    let c = compile(source, EmitOptions { ownership_move: FactUse::Off, ..EmitOptions::default() });
    assert!(!c.contains("FC_MOVE("), "{c}");
}

/// Two written arrays with two forms of index each: their tests and
/// pointers come in one order, whatever a hash set's would be.
#[test]
fn split_arrays_are_written_in_one_order() {
    let source = "fn f(n: int) -> [int] {\n    mut a = [0].repeat(2 * n)\n    mut b = [0].repeat(2 * n)\n    mut c = [0].repeat(2 * n)\n    for i in 0..n {\n        a[i] = i\n        a[i + n] = i\n        b[i] = i\n        b[i + n] = i\n        c[i] = i\n        c[i + n] = i\n    }\n    return [a, b, c].flatten()\n}\nfn main() {\n    print(f(3))\n}\n";
    let options = || EmitOptions {
        range_loops: FactUse::Proven,
        bounds_affine: FactUse::Proven,
        noalias: FactUse::Proven,
        loop_outline: true,
        form_pointers: true,
        ..EmitOptions::default()
    };
    let first = compile(source, options());
    assert!(first.contains("FC_IVDEP\n"), "{first}");
    for _ in 0..20 {
        assert!(compile(source, options()) == first, "the same program gave different C");
    }
}
