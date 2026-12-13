//! `fastc agent` and `fastc capabilities`: references for tools and agents.

use super::protocol_json::{Json, decode, encode};
use std::collections::BTreeMap;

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

// Project the embedded registry rather than maintaining a second API inventory.
fn capability_query(name: &str, key: Option<&str>) -> Result<String, i32> {
    if !["commands", "features", "std_modules", "formats", "diagnostics", "status_levels"].contains(&name) {
        return Err(2);
    }
    let Json::Object(mut registry) = decode(CAPABILITIES, 262144, 16384).map_err(|_| 3)? else {
        return Err(3);
    };
    let mut data = registry.remove(name).ok_or(3)?;
    if let Some(key) = key {
        let Json::Object(mut entries) = data else { return Err(3); };
        data = entries.remove(key).ok_or(2)?;
    }
    let mut response = BTreeMap::from([
        ("schema".into(), Json::String("fastc.agent.query.v1".into())),
        ("section".into(), Json::String(name.into())),
        ("data".into(), data),
    ]);
    if let Some(key) = key { response.insert("key".into(), Json::String(key.into())); }
    encode(&Json::Object(response), 262144, 16384).map_err(|_| 3)
}

fn capability_section(name: &str) -> Result<String, i32> {
    capability_query(name, None)
}

fn topic_catalog() -> Result<String, i32> {
    let mut topics = Vec::new();
    for (id, heading) in TOPICS {
        let section = agent_topic(id).ok_or(3)?;
        topics.push(Json::Object(BTreeMap::from([
            ("id".into(), Json::String((*id).into())),
            ("heading".into(), Json::String((*heading).into())),
            ("section_bytes".into(), Json::Number(section.len().to_string())),
        ])));
    }
    encode(&Json::Object(BTreeMap::from([
        ("schema".into(), Json::String("fastc.agent.topics.v1".into())),
        ("topics".into(), Json::Array(topics)),
    ])), 262144, 16384).map_err(|_| 3)
}

// A context packet is all-or-nothing: never silently truncate syntax examples.
fn context_packet(budget: usize, names: &[String]) -> Result<String, i32> {
    if !(128..=262144).contains(&budget) || names.is_empty() || names.len() > TOPICS.len() {
        return Err(2);
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut sections = Vec::new();
    for name in names {
        if !seen.insert(name.as_str()) { return Err(2); }
        let section = agent_topic(name).ok_or(2)?;
        sections.push(Json::Object(BTreeMap::from([
            ("id".into(), Json::String(name.clone())),
            ("text".into(), Json::String(format!("## {section}"))),
        ])));
    }
    encode(&Json::Object(BTreeMap::from([
        ("schema".into(), Json::String("fastc.agent.context.v1".into())),
        ("sections".into(), Json::Array(sections)),
    ])), budget - 1, 16384).map_err(|_| 2)
}

pub(super) fn cmd_agent(args: &[String]) -> i32 {
    match args {
        [] => { print!("{AGENT_GUIDE}"); 0 }
        [flag] if flag == "--help" => { println!("usage: fastc agent [topics [--json] | topic NAME | query SECTION [KEY] | context BYTES TOPIC...]"); 0 }
        [command, budget, names @ ..] if command == "context" => {
            match budget.parse::<usize>().ok().and_then(|n| context_packet(n, names).ok()) {
                Some(json) => { println!("{json}"); 0 }
                None => { eprintln!("error: invalid context request or byte budget exceeded"); 2 }
            }
        },
        [command, name, key] if command == "query" => match capability_query(name, Some(key)) {
            Ok(json) => { println!("{json}"); 0 }
            Err(code) => { eprintln!("error: unavailable capability entry"); code }
        },
        [command, name] if command == "query" => match capability_section(name) {
            Ok(json) => { println!("{json}"); 0 }
            Err(code) => { eprintln!("error: unavailable capability section"); code }
        },
        [command, flag] if command == "topics" && flag == "--json" => match topic_catalog() {
            Ok(json) => { println!("{json}"); 0 }
            Err(code) => { eprintln!("error: invalid topic catalog"); code }
        },
        [command] if command == "topics" => {
            for (id, heading) in TOPICS { println!("{id}\t{heading}"); }
            0
        }
        [command, name] if command == "topic" => match agent_topic(name) {
            Some(section) => { println!("## {section}"); 0 }
            None => { eprintln!("error: unknown agent topic"); 2 }
        },
        _ => { eprintln!("error: expected fastc agent [topics [--json] | topic NAME | query SECTION [KEY] | context BYTES TOPIC...]"); 2 }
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

#[test]
fn agent_query_matches_authoritative_registry() {
    let Json::Object(mut registry) = decode(CAPABILITIES, 262144, 16384).unwrap() else { panic!("registry object") };
    for name in ["commands", "features", "std_modules", "formats", "diagnostics", "status_levels"] {
        let output = capability_section(name).unwrap();
        let Json::Object(mut response) = decode(&output, 262144, 16384).unwrap() else { panic!("response object") };
        assert_eq!(response.remove("data"), registry.remove(name));
        assert_eq!(response.remove("section"), Some(Json::String(name.into())));
        assert_eq!(output, capability_section(name).unwrap());
    }
    assert_eq!(capability_section("../secret"), Err(2));
}

#[test]
fn agent_query_exact_entry() {
    let Json::Object(mut registry) = decode(CAPABILITIES, 262144, 16384).unwrap() else { panic!("registry object") };
    let Json::Object(mut commands) = registry.remove("commands").unwrap() else { panic!("commands object") };
    let output = capability_query("commands", Some("check")).unwrap();
    let Json::Object(mut response) = decode(&output, 262144, 16384).unwrap() else { panic!("response object") };
    assert_eq!(response.remove("data"), commands.remove("check"));
    assert_eq!(response.remove("key"), Some(Json::String("check".into())));
    assert_eq!(capability_query("commands", Some("../secret")), Err(2));
    assert_eq!(capability_query("features", Some("missing")), Err(2));
}

#[test]
fn topic_catalog_matches_embedded_sections() {
    let output = topic_catalog().unwrap();
    let Json::Object(mut response) = decode(&output, 262144, 16384).unwrap() else { panic!("catalog object") };
    let Json::Array(items) = response.remove("topics").unwrap() else { panic!("topics array") };
    assert_eq!(items.len(), TOPICS.len());
    for (item, (id, heading)) in items.into_iter().zip(TOPICS.iter()) {
        let Json::Object(mut entry) = item else { panic!("topic object") };
        assert_eq!(entry.remove("id"), Some(Json::String((*id).into())));
        assert_eq!(entry.remove("heading"), Some(Json::String((*heading).into())));
        assert_eq!(entry.remove("section_bytes"), Some(Json::Number(agent_topic(id).unwrap().len().to_string())));
    }
    assert_eq!(output, topic_catalog().unwrap());
}

#[test]
fn context_packet_is_exact_and_budgeted() {
    let names = vec!["workflow".into(), "resources".into()];
    let output = context_packet(262144, &names).unwrap();
    assert_eq!(context_packet(output.len() + 1, &names).unwrap(), output);
    assert_eq!(context_packet(output.len(), &names), Err(2));
    assert_eq!(context_packet(262144, &["workflow".into(), "workflow".into()]), Err(2));
    assert_eq!(context_packet(262144, &["../secret".into()]), Err(2));
    assert_eq!(context_packet(262144, &[]), Err(2));
    let Json::Object(mut response) = decode(&output, 262144, 16384).unwrap() else { panic!("packet object") };
    let Json::Array(sections) = response.remove("sections").unwrap() else { panic!("sections array") };
    for (section, name) in sections.into_iter().zip(names.iter()) {
        let Json::Object(mut entry) = section else { panic!("section object") };
        assert_eq!(entry.remove("text"), Some(Json::String(format!("## {}", agent_topic(name).unwrap()))));
    }
}
