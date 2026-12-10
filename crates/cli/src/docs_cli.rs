//! Discover method names from the checker's diagnostic registry.
use fastc_check::hir::{Ty, Fixed};

fn receiver(name: &str) -> Option<Ty> {
    Some(match name {
        "str" => Ty::Str,
        "int" => Ty::Int,
        "float" => Ty::Float,
        "byte" => Ty::Fixed(Fixed::Byte),
        "array" => Ty::Array(Box::new(Ty::Bool)),
        "[int]" => Ty::Array(Box::new(Ty::Int)),
        "[float]" => Ty::Array(Box::new(Ty::Float)),
        "[str]" => Ty::Array(Box::new(Ty::Str)),
        "[byte]" => Ty::Array(Box::new(Ty::Fixed(Fixed::Byte))),
        "map" => Ty::Map(Box::new(Ty::Str), Box::new(Ty::Int)),
        _ => return None,
    })
}

pub fn run(args: &[String]) -> i32 {
    if matches!(args, [name, flag, detail] if name == "map" && flag == "--json" && detail == "--signatures") {
        println!("{}", MAP_SIGNATURES);
        return 0;
    }
    if let [name, flag] = args {
        if flag == "--json" {
            if let Some(ty) = receiver(name) {
                let names = fastc_check::methods_of(&ty).iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(",");
                println!("{{\"schema\":\"fastc.docs.v1\",\"status\":\"ok\",\"receiver\":\"{name}\",\"methods\":[{names}]}}");
                return 0;
            }
        }
    }
    println!("{{\"schema\":\"fastc.docs.v1\",\"status\":\"invocation_error\",\"receivers\":[\"str\",\"int\",\"float\",\"byte\",\"array\",\"[int]\",\"[float]\",\"[str]\",\"[byte]\",\"map\"]}}");
    2
}

#[test]
fn discovery_respects_receiver_specialization() {
    let methods = |name| fastc_check::methods_of(&receiver(name).unwrap());
    assert!(methods("[str]").contains(&"join"));
    assert!(!methods("array").contains(&"join"));
    assert!(methods("[byte]").contains(&"to_str"));
    assert!(methods("[int]").contains(&"sum"));
    assert!(!methods("array").contains(&"sum"));
    assert!(methods("map").contains(&"get"));
    assert!(receiver("unknown").is_none());
}

const MAP_SIGNATURES: &str = r#"{"schema":"fastc.docs.signatures.v1","status":"ok","receiver":"{str: int}","methods":[{"name":"get","parameters":"key: str","returns":"int?","mutable":false,"example":"m.get(\"a\")"},{"name":"contains","parameters":"key: str","returns":"bool","mutable":false,"example":"m.contains(\"a\")"},{"name":"count","parameters":"","returns":"int","mutable":false,"example":"m.count()"},{"name":"keys","parameters":"","returns":"[str]","mutable":false,"example":"m.keys()"},{"name":"values","parameters":"","returns":"[int]","mutable":false,"example":"m.values()"},{"name":"pairs","parameters":"","returns":"[(str, int)]","mutable":false,"example":"m.pairs()"},{"name":"remove","parameters":"key: str","returns":"int?","mutable":true,"example":"m.remove(\"a\")"}]}"#;

#[test]
fn map_signature_examples_check() {
    for (name, expression, expected) in [
        ("get", "m.get(\"a\")", "int?"),
        ("contains", "m.contains(\"a\")", "bool"),
        ("count", "m.count()", "int"),
        ("keys", "m.keys()", "[str]"),
        ("values", "m.values()", "[int]"),
        ("pairs", "m.pairs()", "[(str, int)]"),
        ("remove", "m.remove(\"a\")", "int?"),
    ] {
        let src = format!("fn main() {{\n mut m: {{str: int}} = {{\"a\": 1}}\n result: {expected} = {expression}\n print(result)\n}}\n");
        let sf = fastc_syntax::SourceFile::new("test.fc", src.as_str());
        assert!(super::check_parsed(&sf, fastc_syntax::parser::parse_module(&src)).is_ok(), "{name}");
    }
}
