//! `fastc agent` and `fastc capabilities`: references for tools and agents.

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
    ("expense_report", include_str!("../../../examples/applications/expense_report.fc")),
    ("pipelines", include_str!("../../../examples/collections/pipelines.fc")),
];

const AGENT_GUIDE: &str = include_str!("../../../docs/agent-quickstart.md");

// A compact projection of the same capability registry used by other tools.
fn agent_manifest() -> Result<String, ()> {
    agent_query(None)
}

fn agent_query(section: Option<&str>) -> Result<String, ()> {
    use super::protocol_json::{Json, decode, encode};
    use std::collections::BTreeMap;
    let Json::Object(mut registry) = decode(CAPABILITIES, 262144, 16384).map_err(|_| ())? else { return Err(()) };
    if let Some(section) = section {
        let data = registry.remove(section).ok_or(())?;
        return encode(&Json::Object(BTreeMap::from([
            ("schema".into(), Json::String("fastc.agent.query.v1".into())),
            ("section".into(), Json::String(section.into())),
            ("data".into(), data),
        ])), 262144, 16384).map_err(|_| ());
    }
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

pub(super) fn cmd_agent(args: &[String]) -> i32 {
    match args {
        [] => { print!("{AGENT_GUIDE}"); 0 }
        [command, flag] if command == "recipes" && flag == "--json" => {
            use super::protocol_json::{Json, encode};
            use std::collections::BTreeMap;
            let value = Json::Object(BTreeMap::from([
                ("schema".into(), Json::String("fastc.recipes.v1".into())),
                ("recipes".into(), Json::Array(RECIPES.iter().map(|(name, source)| Json::Object(BTreeMap::from([
                    ("name".into(), Json::String((*name).into())),
                    ("source_bytes".into(), Json::Number(source.len().to_string())),
                    ("validation".into(), Json::String("requires_local_validation".into())),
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
        [query, section] if query == "query" && matches!(section.as_str(), "commands" | "features" | "std_modules" | "formats" | "diagnostics" | "status_levels") => match agent_query(Some(section)) {
            Ok(json) => { println!("{json}"); 0 }
            Err(()) => { eprintln!("error: invalid embedded agent registry"); 3 }
        },
        [flag] if flag == "--help" => { println!("usage: fastc agent [--json | query SECTION | recipes [--json] | recipe NAME]"); 0 }
        _ => { eprintln!("error: expected fastc agent [--json | query SECTION | recipes [--json] | recipe NAME]"); 2 }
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
fn agent_manifest_matches_registry() {
    use super::protocol_json::{Json, decode};
    let Json::Object(manifest) = decode(&agent_manifest().unwrap(), 262144, 16384).unwrap() else { panic!("manifest") };
    let Json::Object(registry) = decode(CAPABILITIES, 262144, 16384).unwrap() else { panic!("registry") };
    assert_eq!(manifest["commands"], registry["commands"]);
    assert_eq!(manifest["schema"], Json::String("fastc.agent.v1".into()));
    assert_eq!(agent_manifest(), agent_manifest());
}

#[test]
fn agent_queries_are_exact_registry_projections() {
    use super::protocol_json::{Json, decode};
    let Json::Object(registry) = decode(CAPABILITIES, 262144, 16384).unwrap() else { panic!("registry") };
    for section in ["commands", "features", "std_modules", "formats", "diagnostics", "status_levels"] {
        let Json::Object(reply) = decode(&agent_query(Some(section)).unwrap(), 262144, 16384).unwrap() else { panic!("reply") };
        assert_eq!(reply["data"], registry[section]);
    }
    assert!(agent_query(Some("missing")).is_err());
    assert_eq!(cmd_agent(&["query".into(), "missing".into()]), 2);
}

#[test]
fn embedded_recipes_parse() {
    for (name, source) in RECIPES {
        let (_, _, diagnostics) = fastc_syntax::parser::parse_module(source);
        assert!(diagnostics.is_empty(), "recipe {name}: {diagnostics:?}");
    }
    assert_eq!(cmd_agent(&["recipe".into(), "../secret".into()]), 2);
}
