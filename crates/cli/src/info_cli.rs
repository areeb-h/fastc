//! `fastc agent` and `fastc capabilities`: references for tools and agents.

const AGENT_GUIDE: &str = include_str!("../../../docs/agent-quickstart.md");

pub(super) fn cmd_agent(args: &[String]) -> i32 {
    match args {
        [] => { print!("{AGENT_GUIDE}"); 0 }
        [flag] if flag == "--help" => { println!("usage: fastc agent"); 0 }
        _ => { eprintln!("error: fastc agent accepts no arguments"); 2 }
    }
}

#[test]
fn agent_reference_embeds_current_examples() {
    for example in [
        include_str!("../../../examples/applications/expense_report.fc"),
        include_str!("../../../examples/collections/pipelines.fc"),
    ] {
        assert!(AGENT_GUIDE.contains(example.trim()));
        let (_, diagnostics) = fastc_syntax::parse(example);
        assert!(diagnostics.is_empty());
    }
    assert_eq!(cmd_agent(&["--unknown".into()]), 2);
}

const CAPABILITIES: &str = include_str!("../../../docs/capabilities-v1.json");

pub(super) fn cmd_capabilities(args: &[String]) -> i32 {
    match args {
        [flag] if flag == "--json" => { print!("{CAPABILITIES}"); 0 }
        [flag] if flag == "--help" => { println!("usage: fastc capabilities --json"); 0 }
        _ => { eprintln!("error: expected fastc capabilities --json"); 2 }
    }
}

#[test]
fn capabilities_argument_contract() {
    assert_eq!(cmd_capabilities(&[]), 2);
    assert_eq!(cmd_capabilities(&["--unknown".into()]), 2);
    assert_eq!(cmd_capabilities(&["--json".into()]), 0);
}
