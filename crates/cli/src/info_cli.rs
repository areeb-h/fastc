//! `fastc agent` and `fastc capabilities`: references for tools and agents.

const AGENT_GUIDE: &str = include_str!("../../../docs/agent-quickstart.md");

const TOPICS: &[(&str, &str)] = &[
    ("workflow", "Workflow"),
    ("syntax", "Syntax examples"),
    ("boundaries", "Boundaries"),
    ("examples", "Offline examples"),
    ("symbols", "Semantic inspection (experimental)"),
    ("resources", "Resource inspection (experimental)"),
    ("apis", "Built-in API discovery (experimental)"),
    ("errors", "SC1 typed failure and named constructor shorthand"),
    ("offline", "Offline agent workflow"),
];

fn agent_topic(name: &str) -> Option<&'static str> {
    let (_, heading) = TOPICS.iter().find(|(id, _)| *id == name)?;
    AGENT_GUIDE.split("\n## ").skip(1).find(|section| {
        section.lines().next() == Some(*heading)
    })
}

pub(super) fn cmd_agent(args: &[String]) -> i32 {
    match args {
        [] => { print!("{AGENT_GUIDE}"); 0 }
        [flag] if flag == "--help" => { println!("usage: fastc agent [topics | topic NAME]"); 0 }
        [command] if command == "topics" => {
            for (id, heading) in TOPICS { println!("{id}\t{heading}"); }
            0
        }
        [command, name] if command == "topic" => match agent_topic(name) {
            Some(section) => { println!("## {section}"); 0 }
            None => { eprintln!("error: unknown agent topic"); 2 }
        },
        _ => { eprintln!("error: expected fastc agent [topics | topic NAME]"); 2 }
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

#[test]
fn agent_topics_are_present_and_bounded() {
    for (id, heading) in TOPICS {
        let section = agent_topic(id).expect("registered guide section");
        assert_eq!(section.lines().next(), Some(*heading));
        assert!(!section.contains("\n## "));
        assert!(section.len() < AGENT_GUIDE.len());
    }
    assert!(agent_topic("../secret").is_none());
    assert_eq!(cmd_agent(&["topic".into(), "unknown".into()]), 2);
}
