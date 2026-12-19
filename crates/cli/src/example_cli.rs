//! Offline source examples; stdout contains only the requested source or names.
const EXAMPLES: &[(&str, &str)] = &[
    ("expense-report", include_str!("../../../examples/applications/expense_report.fc")),
    ("pipelines", include_str!("../../../examples/collections/pipelines.fc")),
    ("word-frequency", include_str!("../../../examples/collections/word_frequency.fc")),
    ("ownership", include_str!("../../../examples/types/ownership.fc")),
    ("loops", include_str!("../../../examples/ownership/loops.fc")),
    ("moves", include_str!("../../../examples/ownership/moves.fc")),
    ("chains", include_str!("../../../examples/ownership/chains.fc")),
    ("reuse", include_str!("../../../examples/ownership/reuse.fc")),
    ("borrow", include_str!("../../../examples/ownership/borrow.fc")),
    ("mut-parameters", include_str!("../../../examples/ownership/mut_parameters.fc")),
    ("region", include_str!("../../../examples/ownership/region.fc")),
    ("blocks", include_str!("../../../examples/ownership/blocks.fc")),
    ("match-values", include_str!("../../../examples/types/match_values.fc")),
    ("wav-header", include_str!("../../../examples/systems/wav_header.fc")),
    ("validation", include_str!("../../../examples/errors/validation.fc")),
    ("tests", include_str!("../../../examples/testing/prices.fc")),
    ("request-line", include_str!("../../../examples/text/request_line.fc")),
    ("line-count", include_str!("../../../examples/io/line_count.fc")),
    ("rounding", include_str!("../../../examples/numeric/rounding.fc")),
    ("bytes", include_str!("../../../examples/numeric/bytes.fc")),
    ("tuples", include_str!("../../../examples/basics/tuples.fc")),
    ("handlers", include_str!("../../../examples/types/handlers.fc")),
];

fn lookup(name: &str) -> Option<&'static str> {
    EXAMPLES.iter().find(|(id, _)| *id == name).map(|(_, source)| *source)
}

pub fn run(args: &[String]) -> i32 {
    match args {
        [] => {
            for (name, _) in EXAMPLES { println!("{name}"); }
            0
        }
        [name] if name == "--help" || name == "-h" => {
            println!("usage: fastc examples [name]");
            0
        }
        [name] => match lookup(name) {
            Some(source) => { print!("{source}"); 0 }
            None => { eprintln!("error: unknown example; run fastc examples to list names"); 2 }
        },
        _ => { eprintln!("error: expected at most one example name"); 2 }
    }
}

#[test]
fn embedded_examples_parse_and_have_unique_names() {
    let mut names = std::collections::BTreeSet::new();
    for (name, source) in EXAMPLES {
        assert!(names.insert(name));
        assert_eq!(lookup(name), Some(*source));
        // Examples may import std modules, so they parse as modules do.
        let (_, _, diagnostics) = fastc_syntax::parser::parse_module(source);
        assert!(diagnostics.is_empty(), "{name}");
    }
    assert!(lookup("../main").is_none());
    assert_eq!(run(&["unknown".into()]), 2);
}
