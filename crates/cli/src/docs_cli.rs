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
