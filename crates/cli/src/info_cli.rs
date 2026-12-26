//! `fastc agent` and `fastc capabilities`: references for tools and agents.

use super::protocol_json::{Json, decode, encode};
use std::collections::BTreeMap;

const RECIPES: &[(&str, &str)] = &[
    ("memory_values", include_str!("../../../examples/recipes/memory_values.fc")),
    ("memory_slices", include_str!("../../../examples/recipes/memory_slices.fc")),
    ("byte_buffer", include_str!("../../../examples/recipes/byte_buffer.fc")),
    ("resource_scan", include_str!("../../../examples/recipes/resource_scan.fc")),
    ("typed_routes", include_str!("../../../examples/recipes/typed_routes.fc")),
    ("authorization", include_str!("../../../examples/recipes/authorization.fc")),
    ("credentials", include_str!("../../../examples/recipes/credentials.fc")),
    ("json_roundtrip", include_str!("../../../examples/recipes/json_roundtrip.fc")),
    ("api_views", include_str!("../../../examples/recipes/api_views.fc")),
    ("generic_interfaces", include_str!("../../../examples/recipes/generic_interfaces.fc")),
    ("reconciliation", include_str!("../../../examples/recipes/reconciliation.fc")),
    ("risk_rules", include_str!("../../../examples/recipes/risk_rules.fc")),
    ("inventory", include_str!("../../../examples/recipes/inventory.fc")),
    ("byte_scanner", include_str!("../../../examples/recipes/byte_scanner.fc")),
    ("bucket_counts", include_str!("../../../examples/recipes/bucket_counts.fc")),
    ("route_tests", include_str!("../../../examples/recipes/route_tests.fc")),
    ("cli_options", include_str!("../../../examples/recipes/cli_options.fc")),
    ("library_api", include_str!("../../../examples/recipes/library_api.fc")),
    ("invoice", include_str!("../../../examples/recipes/invoice.fc")),
    ("secure_ledger", include_str!("../../../examples/recipes/secure_ledger.fc")),
    ("parallel_stats", include_str!("../../../examples/recipes/parallel_stats.fc")),
    ("transfer", include_str!("../../../examples/recipes/transfer.fc")),
    ("uuid_keys", include_str!("../../../examples/recipes/uuid_keys.fc")),
    ("timing", include_str!("../../../examples/recipes/timing.fc")),
    ("expense_report", include_str!("../../../examples/applications/expense_report.fc")),
    ("pipelines", include_str!("../../../examples/collections/pipelines.fc")),
];

/// `fastc version`, `--version` or `-V`: `fastc X.Y.Z`, the compiler's
/// version. Anything after it is a usage error, exit 2.
pub fn cmd_version(args: &[String]) -> i32 {
    if !args.is_empty() {
        eprintln!("usage: fastc version");
        return 2;
    }
    println!("fastc {}", super::VERSION);
    0
}

const AGENT_GUIDE: &str = include_str!("../../../docs/agent-quickstart.md");
const AGENT_CHEATSHEET: &str = include_str!("../../../docs/agent-cheatsheet.md");

const TOPICS: &[(&str, &str)] = &[
    ("start", "Start here"),
    ("workflow", "Workflow"),
    ("syntax", "Syntax examples"),
    ("tests", "Tests (Preview)"),
    ("logging", "Output and logging (experimental)"),
    ("par", "Data parallelism: std.par (experimental)"),
    ("mistakes", "Common mistakes"),
    ("boundaries", "Boundaries"),
    ("examples", "Offline examples"),
    ("symbols", "Semantic inspection (experimental)"),
    ("resources", "Resource inspection (experimental)"),
    ("apis", "Built-in API discovery (experimental)"),
    ("errors", "SC1 typed failure and named constructor shorthand"),
    ("offline", "Offline agent workflow"),
    ("views", "Experimental: declarative views"),
    ("editor", "Editor and resource analysis (experimental)"),
];

fn agent_topic(name: &str) -> Option<&'static str> {
    let (_, heading) = TOPICS.iter().find(|(id, _)| *id == name)?;
    AGENT_GUIDE.split("\n## ").skip(1).find(|section| {
        section.lines().next() == Some(*heading)
    })
}

// A compact projection of the same capability registry used by other tools.
fn agent_manifest() -> Result<String, ()> {
    let Json::Object(mut registry) = decode(CAPABILITIES, 262144, 16384).map_err(|_| ())? else { return Err(()) };
    let commands = registry.remove("commands").ok_or(())?;
    let manifest = Json::Object(BTreeMap::from([
        ("schema".into(), Json::String("fastc.agent.v1".into())),
        ("commands".into(), commands),
        ("capability_source".into(), Json::String("fastc capabilities --json".into())),
        ("execution_policy".into(), Json::String("Discovery only; never execute project code or fetch packages implicitly".into())),
        ("resource_scope".into(), Json::String("Saved source; observational facts are not optimization guarantees".into())),
    ]));
    encode(&manifest, 262144, 16384).map_err(|_| ())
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
        [command] if command == "cheatsheet" => { print!("{AGENT_CHEATSHEET}"); 0 }
        [command, flag] if command == "recipes" && flag == "--json" => {
            use super::protocol_json::{Json, encode};
            use std::collections::BTreeMap;
            let value = Json::Object(BTreeMap::from([
                ("schema".into(), Json::String("fastc.recipes.v1".into())),
                ("recipes".into(), Json::Array(RECIPES.iter().map(|(name, source)| Json::Object(BTreeMap::from([
                    ("name".into(), Json::String((*name).into())),
                    ("source_bytes".into(), Json::Number(source.len().to_string())),
                    // crates/cli/tests/embedded_examples.rs checks, runs and
                    // tests every recipe against this compiler.
                    ("validation".into(), Json::String("checked_run_tested".into())),
                ]))).collect())),
            ]));
            match encode(&value, 262144, 16384) {
                Ok(json) => { println!("{json}"); 0 }
                Err(_) => { eprintln!("error: recipe catalog budget"); 3 }
            }
        },
        [command] if command == "recipes" => {
            print!("{}", include_str!("../../../docs/agent-recipes.md"));
            0
        }
        [command, name] if command == "recipe" => match RECIPES.iter().find(|(id, _)| *id == name.as_str()) {
            Some((_, source)) => { print!("{source}"); 0 }
            None => { eprintln!("error: unknown recipe"); 2 }
        },
        [flag] if flag == "--json" => match agent_manifest() {
            Ok(json) => { println!("{json}"); 0 }
            Err(()) => { eprintln!("error: invalid embedded agent registry"); 3 }
        },
        [flag] if flag == "--help" || flag == "-h" => { println!("usage: fastc agent [cheatsheet | --json | topics [--json] | topic NAME | query SECTION [KEY] | context BYTES TOPIC... | recipes [--json] | recipe NAME]"); 0 }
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
        _ => { eprintln!("error: expected fastc agent [cheatsheet | --json | topics [--json] | topic NAME | query SECTION [KEY] | context BYTES TOPIC... | recipes [--json] | recipe NAME]"); 2 }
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

pub(crate) const CAPABILITIES: &str = include_str!("../../../docs/capabilities-v1.json");

pub(super) fn cmd_capabilities(args: &[String]) -> i32 {
    match args {
        [flag] if flag == "--json" => { print!("{CAPABILITIES}"); 0 }
        [flag] if flag == "--help" || flag == "-h" => { println!("usage: fastc capabilities --json"); 0 }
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
fn agent_manifest_matches_registry() {
    let Json::Object(manifest) = decode(&agent_manifest().unwrap(), 262144, 16384).unwrap() else { panic!("manifest") };
    let Json::Object(registry) = decode(CAPABILITIES, 262144, 16384).unwrap() else { panic!("registry") };
    assert_eq!(manifest["commands"], registry["commands"]);
    assert_eq!(manifest["schema"], Json::String("fastc.agent.v1".into()));
    assert_eq!(agent_manifest(), agent_manifest());
}

#[test]
fn embedded_recipes_parse() {
    for (name, source) in RECIPES {
        let (_, _, diagnostics) = fastc_syntax::parser::parse_module(source);
        assert!(diagnostics.is_empty(), "recipe {name}: {diagnostics:?}");
    }
    assert_eq!(cmd_agent(&["recipe".into(), "../secret".into()]), 2);
}

#[test]
fn agent_cheatsheet_is_compact_and_valid_fastc() {
    assert_eq!(cmd_agent(&["cheatsheet".into()]), 0);
    assert!(AGENT_CHEATSHEET.len() <= 6000, "cheatsheet grew to {} bytes", AGENT_CHEATSHEET.len());
    let start = AGENT_CHEATSHEET.find("```fastc\n").expect("cheatsheet fastc example") + "```fastc\n".len();
    let end = AGENT_CHEATSHEET[start..].find("\n```").expect("closing fence") + start;
    let (_, _, diagnostics) = fastc_syntax::parser::parse_module(&AGENT_CHEATSHEET[start..end]);
    assert!(diagnostics.is_empty(), "cheatsheet example: {diagnostics:?}");
}

#[test]
fn the_guide_starts_with_its_task_router() {
    // Later sections must not bury the discovery checklist.
    assert_eq!(AGENT_GUIDE.split("\n## ").nth(1).and_then(|s| s.lines().next()), Some("Start here"));
    assert_eq!(TOPICS[0].0, "start");
    for name in ["route_tests", "cli_options", "library_api"] {
        assert!(agent_topic("start").unwrap().contains(name), "the router names recipe {name}");
        assert!(RECIPES.iter().any(|(id, _)| *id == name), "recipe {name} is embedded");
    }
}

/// B5.1: the small app path opens the guide, and every recipe, topic and
/// std module it names exists, so a reader can follow it without the rest.
#[test]
fn the_small_app_path_opens_the_guide_and_names_what_exists() {
    let start = agent_topic("start").unwrap();
    let path = start.split("\n\n").next().unwrap();
    assert!(path.contains("Small app path") && path.contains("Skip for apps"), "{path}");
    assert!(AGENT_GUIDE.find("Small app path").unwrap() < 1000, "the path is the first thing after the guide's preface");
    let words: Vec<&str> = path.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.')).filter(|w| !w.is_empty()).collect();
    for pair in words.windows(2) {
        match pair {
            ["topic", name] => assert!(agent_topic(name).is_some(), "topic {name}"),
            ["recipe", name] => assert!(RECIPES.iter().any(|(id, _)| id == name), "recipe {name}"),
            [_, name] if name.starts_with("std.") => assert!(super::std_docs::module_source(name).is_some(), "{name}"),
            _ => {}
        }
    }
    for name in ["route_tests", "cli_options", "transfer"] {
        assert!(path.contains(&format!("`{name}`")) && RECIPES.iter().any(|(id, _)| *id == name), "recipe {name}");
    }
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
