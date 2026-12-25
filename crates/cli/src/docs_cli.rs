//! Discover method names from the checker's diagnostic registry.
use fastc_check::hir::{bound, Dec, Fixed, Ty, TyParam};

fn receiver(name: &str) -> Option<Ty> {
    Some(match name {
        "str" => Ty::Str,
        "int" => Ty::Int,
        "float" => Ty::Float,
        "decimal" => Ty::Decimal(Dec { digits: 18, scale: 2 }),
        "byte" => Ty::Fixed(Fixed::Byte),
        // Any element type: `T`, as able as an element can be, so every
        // method is listed with what it needs of `T`.
        "array" => Ty::Array(Box::new(element())),
        "[int]" => Ty::Array(Box::new(Ty::Int)),
        "[float]" => Ty::Array(Box::new(Ty::Float)),
        "[str]" => Ty::Array(Box::new(Ty::Str)),
        "[byte]" => Ty::Array(Box::new(Ty::Fixed(Fixed::Byte))),
        "map" => Ty::Map(Box::new(Ty::Str), Box::new(Ty::Int)),
        "Block" => Ty::Block(Box::new(Ty::Fixed(Fixed::Byte))),
        _ => return None,
    })
}

/// The element type of the generic `array` receiver.
fn element() -> Ty {
    Ty::Param(TyParam { index: 0, name: "T".into(), bounds: bound::EQ | bound::ORDERED | bound::HASH | bound::SHOW | bound::DATA | bound::LOG, ifaces: vec![] })
}

/// A receiver's methods: the checker's, and for the generic `array`
/// receiver also `flatten`, which an array has when `T` is an array.
fn methods(ty: &Ty) -> Vec<&'static str> {
    let mut names = fastc_check::methods_of(ty);
    if matches!(ty, Ty::Array(e) if matches!(**e, Ty::Param(_))) {
        names.push("flatten");
        names.sort_unstable();
    }
    names
}

fn signature_coverage(ty: &Ty) -> &'static str {
    match ty {
        Ty::Array(_) | Ty::Decimal(_) => "registered_method_names",
        Ty::Str => "simple_text_and_mutation_subset",
        _ => "zero_argument_builtin_subset",
    }
}

#[test]
fn signature_coverage_preserves_receiver_contract() {
    for name in ["array", "[int]", "[float]", "[str]", "[byte]"] {
        assert_eq!(signature_coverage(&receiver(name).unwrap()), "registered_method_names");
    }
    assert_eq!(signature_coverage(&Ty::Str), "simple_text_and_mutation_subset");
    assert_eq!(signature_coverage(&Ty::Float), "zero_argument_builtin_subset");
}

pub fn run(args: &[String]) -> i32 {
    match args {
        [flag, file] if flag == "--openapi" => return openapi(None, file),
        [flag, version, file] if flag == "--openapi" => return openapi(Some(version), file),
        [flag, file] if flag == "--logs" => return crate::docs_logs::run(file, false),
        [flag, check, file] if flag == "--logs" && check == "--check-index" => return crate::docs_logs::run(file, true),
        _ => {}
    }
    if let [name, flag] = args {
        if flag == "--source" {
            // The std module's source as shipped: what its exports do, read
            // instead of guessed.
            if let Some(source) = crate::std_docs::module_source(name) {
                print!("{source}");
                return 0;
            }
        }
    }
    if matches!(args, [name, flag, detail] if name == "map" && flag == "--json" && detail == "--signatures") {
        println!("{}", map_signatures());
        return 0;
    }
    if let [name, flag, detail] = args {
        if flag == "--json" && detail == "--signatures" {
            // A module's listing already gives every export's full signature.
            if let Some(docs) = crate::std_docs::module_docs(name) {
                println!("{docs}");
                return 0;
            }
            if let Some(ty) = receiver(name) {
                let methods = simple_signatures(&ty);
                let coverage = signature_coverage(&ty);
                println!(r#"{{"schema":"fastc.docs.signatures.v1","status":"ok","receiver":"{name}","coverage":"{coverage}","methods":[{methods}]}}"#);
                return 0;
            }
        }
    }
    if let [name, flag] = args {
        if flag == "--json" {
            if let Some(docs) = crate::std_docs::module_docs(name) {
                println!("{docs}");
                return 0;
            }
            if let Some(ty) = receiver(name) {
                let names = methods(&ty).iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(",");
                println!("{{\"schema\":\"fastc.docs.v1\",\"status\":\"ok\",\"receiver\":\"{name}\",\"methods\":[{names}]}}");
                return 0;
            }
        }
    }
    println!("{{\"schema\":\"fastc.docs.v1\",\"status\":\"invocation_error\",\"receivers\":[\"str\",\"int\",\"float\",\"decimal\",\"byte\",\"array\",\"[int]\",\"[float]\",\"[str]\",\"[byte]\",\"map\",\"Block\"],\"modules\":[{}]}}",
        crate::std_docs::module_names().iter().map(|m| format!("\"{m}\"")).collect::<Vec<_>>().join(","));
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

fn map_signatures() -> String {
    let k = Ty::Str;
    let v = Ty::Int;
    let methods = fastc_check::methods_of(&receiver("map").unwrap()).iter().map(|name| {
        let (parameter, result, mutable) = fastc_check::map_signature(name, &k, &v).expect("map registry must agree");
        let (params, arg) = match parameter {
            Some(t) => (format!("key: {}", t.name()), r#"\"a\""#),
            None => (String::new(), ""),
        };
        format!(r#"{{"name":"{name}","parameters":"{params}","returns":"{}","mutable":{mutable},"example":"m.{name}({arg})"}}"#, result.name())
    }).collect::<Vec<_>>().join(",");
    format!(r#"{{"schema":"fastc.docs.signatures.v1","status":"ok","receiver":"{{str: int}}","methods":[{methods}]}}"#)
}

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
        ("copy", "m.copy()", "{str: int}"),
    ] {
        let src = format!("fn main() {{\n mut m: {{str: int}} = {{\"a\": 1}}\n result: {expected} = {expression}\n print(result)\n}}\n");
        let sf = fastc_syntax::SourceFile::new("test.fc", src.as_str());
        assert!(super::check_parsed(&sf, fastc_syntax::parser::parse_module(&src)).is_ok(), "{name}");
    }
}

#[test]
fn map_signature_registry_is_complete() {
    for name in fastc_check::methods_of(&receiver("map").unwrap()) {
        assert!(fastc_check::map_signature(name, &Ty::Int, &Ty::Bool).is_some());
    }
    assert_eq!(fastc_check::map_signature("get", &Ty::Int, &Ty::Bool), Some((Some(Ty::Int), Ty::Opt(Box::new(Ty::Bool)), false)));
    assert!(map_signatures().contains(r#""returns":"int?""#));
}

/// A decimal's methods (ADR 0086), on `n`: `[P, S]` is the result the
/// arguments decide, written out in the language reference.
fn decimal_signature(name: &str, n: &str) -> String {
    let (parameters, returns, args) = match name {
        "round" => ("scale: S, mode: MODE", "decimal[P, S]", "scale: 1, mode: HalfEven"),
        "div" => ("by: decimal, scale: S, mode: MODE", "decimal[P, S]", "3, scale: 2, mode: HalfEven"),
        "checked_div" => ("by: decimal, scale: S, mode: MODE", "decimal[P, S]?", "3, scale: 2, mode: HalfEven"),
        "fit" => ("P, S", "decimal[P, S]", "10, 2"),
        "checked_fit" => ("P, S", "decimal[P, S]?", "10, 2"),
        "min" | "max" => ("other: SELF", "SELF", "y"),
        "to_float" => ("", "float", ""),
        "units" => ("", "int", ""),
        _ => ("", "SELF", ""),
    };
    let own = |s: &str| s.replace("SELF", n);
    format!(r#"{{"name":"{name}","parameters":"{}","returns":"{}","mutable":false,"example":"x.{name}({args})"}}"#, own(parameters), own(returns))
}

fn simple_signatures(ty: &Ty) -> String {
    methods(ty).iter().filter_map(|name| {
        if *name == "copy" {
            return Some(format!(r#"{{"name":"copy","parameters":"","returns":"{}","mutable":false,"example":"x.copy()"}}"#, ty.name()));
        }
        if matches!(*name, "min" | "max") && (ty.is_integer() || *ty == Ty::Float) || matches!(*name, "wrapping_add" | "wrapping_sub" | "wrapping_mul") && ty.is_integer() {
            let n = ty.name();
            return Some(format!(r#"{{"name":"{name}","parameters":"other: {n}","returns":"{n}","mutable":false,"example":"x.{name}(y)"}}"#));
        }
        if let Ty::Decimal(_) = ty {
            return Some(decimal_signature(name, &ty.name()));
        }
        if let Ty::Array(elem) = ty {
            if *name == "take" {
                return Some(format!(r#"{{"name":"take","parameters":"count: int","returns":"{}","mutable":false,"example":"x.take(1)"}}"#, ty.name()));
            }
            if *name == "contains" {
                let arg = if **elem == Ty::Str { r#"\"a\""# } else { "x" };
                return Some(format!(r#"{{"name":"contains","parameters":"value: {}","returns":"bool","mutable":false,"constraints":"T must support ==","example":"x.contains({arg})"}}"#, elem.name()));
            }
            if *name == "repeat" {
                return Some(format!(r#"{{"name":"repeat","parameters":"times: int","returns":"{}","mutable":false,"example":"x.repeat(3)"}}"#, ty.name()));
            }
            if matches!(*name, "first" | "last") {
                let constraints = if matches!(**elem, Ty::Param(_)) { r#","constraints":"T isn't optional""# } else { "" };
                return Some(format!(r#"{{"name":"{name}","parameters":"","returns":"{}?","mutable":false{constraints},"example":"x.{name}()"}}"#, elem.name()));
            }
            if *name == "sort" {
                return Some(format!(r#"{{"name":"sort","parameters":"range: a..b (optional)","returns":"nothing","mutable":true,"constraints":"{} must be orderable","example":"x.sort()"}}"#, elem.name()));
            }
            if *name == "flatten" {
                if matches!(**elem, Ty::Param(_)) {
                    return Some(r#"{"name":"flatten","parameters":"","returns":"[U]","mutable":false,"constraints":"T is an array, [U]","example":"x.flatten()"}"#.into());
                }
                return Some(format!(r#"{{"name":"flatten","parameters":"","returns":"{}","mutable":false,"example":"x.flatten()"}}"#, elem.name()));
            }
            if let Some(signature) = byte_order_signature(name) {
                return Some(signature);
            }
            if *name == "to_str" && **elem == Ty::Fixed(Fixed::Byte) {
                return Some(r#"{"name":"to_str","parameters":"","returns":"str fails InvalidUtf8","mutable":false,"example":"x.to_str()"}"#.into());
            }
            if let Some((parameters, returns, args)) = fastc_check::each_signature(name, elem) {
                let constraints = match *name { "map" => "U must be a value type", "sort_by" => "K must be orderable", _ => "" };
                return Some(format!(r#"{{"name":"{name}","parameters":"{parameters}","returns":"{returns}","mutable":false,"constraints":"{constraints}","example":"x.{name}({args})"}}"#));
            }
        }
        if let Some((parameter, result)) = fastc_check::mutation_signature(ty, name) {
            let (params, arg) = match parameter {
                Some(t) => {
                    let arg = match t {
                        Ty::Str => r#"\"a\""#,
                        Ty::Int => "1",
                        Ty::Float => "1.0",
                        Ty::Bool => "true",
                        Ty::Fixed(Fixed::Byte) => "1.to(byte)",
                        Ty::Array(_) => "x",
                        Ty::Param(_) => "value",
                        _ => return None,
                    };
                    let param = match (*name, &t) {
                        (_, Ty::Array(_)) => "items",
                        ("truncate", _) => "count",
                        _ => "value",
                    };
                    (format!("{param}: {}", t.name()), arg)
                }
                None => (String::new(), ""),
            };
            return Some(format!(r#"{{"name":"{name}","parameters":"{params}","returns":"{}","mutable":true,"example":"x.{name}({arg})"}}"#, result.name()));
        }
        let (params, result) = if let Some(result) = fastc_check::simple_method_result(ty, name) {
            (vec![], result)
        } else {
            let (_, params, result) = fastc_check::text_signature(ty, name)?;
            (params, result)
        };
        let parameters = params.iter().enumerate().map(|(i, t)| format!("{}: {}", parameter_name(name, i), t.name())).collect::<Vec<_>>().join(", ");
        let args = params.iter().enumerate().map(|(i, t)| if *t == Ty::Str { if name == &"replace" && i == 1 { r#"\"b\""# } else { r#"\"a\""# } } else { "1" }).collect::<Vec<_>>().join(", ");
        Some(format!(r#"{{"name":"{name}","parameters":"{parameters}","returns":"{}","mutable":false,"example":"x.{name}({args})"}}"#, result.name()))
    }).collect::<Vec<_>>().join(",")
}

#[test]
fn simple_signatures_follow_checker() {
    assert_eq!(fastc_check::simple_method_result(&Ty::Float, "sqrt"), Some(Ty::Float));
    assert_eq!(fastc_check::simple_method_result(&Ty::Int, "sqrt"), None);
    assert!(simple_signatures(&Ty::Float).contains(r#""name":"sqrt""#));
    assert!(simple_signatures(&receiver("[int]").unwrap()).contains(r#""name":"sum""#));
    assert!(!simple_signatures(&receiver("[str]").unwrap()).contains(r#""name":"sum""#));
}

#[test]
fn the_generic_array_receiver_names_its_element_type() {
    let ty = receiver("array").unwrap();
    let names = methods(&ty);
    // Every method an array of some element type has.
    for elem in [Ty::Int, Ty::Str, Ty::Bool, Ty::Array(Box::new(Ty::Int))] {
        for name in fastc_check::methods_of(&Ty::Array(Box::new(elem))) {
            assert!(names.contains(&name) || matches!(name, "sum" | "join"), "{name}");
        }
    }
    assert!(names.contains(&"sort") && names.contains(&"flatten") && !names.contains(&"join"));
    let signatures = simple_signatures(&ty);
    assert_eq!(signatures.matches(r#""name":"#).count(), names.len());
    assert!(!signatures.contains("bool]") && !signatures.contains("fn(bool)") && !signatures.contains("value: bool"), "{signatures}");
    for part in [r#""parameters":"predicate: fn(T) -> bool""#, r#""returns":"[(int, T)]""#, r#""returns":"T?""#, r#""constraints":"T must be orderable""#, r#""constraints":"T is an array, [U]""#, r#""parameters":"value: T""#] {
        assert!(signatures.contains(part), "{part} in {signatures}");
    }
    assert!(!signatures.contains(r#""returns":"unit""#));
}

#[test]
fn text_signature_examples_check() {
    for name in fastc_check::methods_of(&Ty::Str) {
        if matches!(name, "push" | "copy") { continue; }
        let (_, params, result) = fastc_check::text_signature(&Ty::Str, name).expect(name);
        let args = params.iter().map(|t| if *t == Ty::Str { "\"a\"" } else { "1" }).collect::<Vec<_>>().join(", ");
        let src = format!("fn main() {{\n x = \"abc\"\n result: {} = x.{name}({args})\n print(result)\n}}\n", result.name());
        let sf = fastc_syntax::SourceFile::new("test.fc", src.as_str());
        assert!(super::check_parsed(&sf, fastc_syntax::parser::parse_module(&src)).is_ok(), "{name}");
    }
}

fn parameter_name(method: &str, index: usize) -> &'static str {
    match (method, index) {
        ("byte_at", 0) => "index",
        ("find" | "find_from" | "find_last" | "contains", 0) => "needle",
        ("find_from", 1) => "start",
        ("starts_with" | "strip_prefix", 0) => "prefix",
        ("ends_with" | "strip_suffix", 0) => "suffix",
        ("split" | "split_once" | "join", 0) => "separator",
        ("replace", 0) => "old",
        ("replace", 1) => "new",
        ("repeat", 0) => "count",
        _ => "value",
    }
}

#[test]
fn text_discovery_uses_meaningful_parameter_names() {
    let signatures = simple_signatures(&Ty::Str);
    assert!(signatures.contains("needle: str, start: int"));
    assert!(signatures.contains("old: str, new: str"));
    assert!(signatures.contains(r#"x.replace(\"a\", \"b\")"#));
    assert!(simple_signatures(&receiver("[str]").unwrap()).contains("separator: str"));
}

#[test]
fn mutation_discovery_matches_checker() {
    assert_eq!(fastc_check::mutation_signature(&Ty::Str, "push"), Some((Some(Ty::Str), Ty::Unit)));
    assert_eq!(fastc_check::mutation_signature(&Ty::Str, "pop"), None);
    for (src, ty) in [("fn main() {\n mut x = [1]\n x.push(2)\n y: int = x.pop()\n print(y)\n}", "[int]"), ("fn main() {\n mut x = \"a\"\n x.push(\"b\")\n print(x)\n}", "str")] {
        let sf = fastc_syntax::SourceFile::new("test.fc", src);
        assert!(super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).is_ok());
        assert!(simple_signatures(&receiver(ty).unwrap()).contains(r#""mutable":true"#));
    }
}

#[test]
fn higher_order_examples_check() {
    for (receiver_name, literal) in [("[int]", "[1, 2]"), ("[float]", "[1.0, 2.0]"), ("[str]", "[\"a\", \"b\"]"), ("array", "[true, false]")] {
        let Ty::Array(elem) = receiver(receiver_name).unwrap() else { unreachable!() };
        for name in ["map", "reduce", "filter", "any", "all", "find", "sort_by"] {
            let (_, _, args) = fastc_check::each_signature(name, &elem).unwrap();
            let src = format!("fn main() {{\n x = {literal}\n result = x.{name}({args})\n print(result)\n}}\n");
            let sf = fastc_syntax::SourceFile::new("test.fc", src.as_str());
            assert!(super::check_parsed(&sf, fastc_syntax::parser::parse_module(&src)).is_ok(), "{receiver_name}: {name}");
        }
    }
}

/// `[byte]`'s byte-order methods (ADR 0069), whose type argument no
/// checker signature describes.
fn byte_order_signature(name: &str) -> Option<String> {
    let order = name.get(name.len().checked_sub(2)?..)?;
    let (parameters, returns, mutable, example) = match name.strip_suffix(order)? {
        "read_" => ("T: type, at: int", "T", false, format!("x.{name}(u32, 0)")),
        "write_" => ("at: int, value: T", "nothing", true, format!("x.{name}(0, 1.to(u16))")),
        "push_" => ("value: T", "nothing", true, format!("x.{name}(1.to(u16))")),
        _ => return None,
    };
    let constraints = match order {
        "le" => "T is i16, u16, i32, u32, int, u64, float or a layout record",
        "be" => "T is i16, u16, i32, u32, int, u64 or float",
        _ => return None,
    };
    Some(format!(r#"{{"name":"{name}","parameters":"{parameters}","returns":"{returns}","mutable":{mutable},"constraints":"{constraints}","example":"{example}"}}"#))
}

#[test]
fn block_discovery_includes_byte_order() {
    let methods = fastc_check::methods_of(&receiver("Block").unwrap());
    for name in ["count", "enumerate", "read_le", "read_be", "write_le", "write_be"] {
        assert!(methods.contains(&name), "{name}: {methods:?}");
    }
    assert!(!methods.contains(&"push_le"), "{methods:?}");
}

#[test]
fn array_signature_inventory_covers_registry() {
    for name in ["array", "[int]", "[float]", "[str]", "[byte]"] {
        let ty = receiver(name).unwrap();
        let signatures = simple_signatures(&ty);
        for method in fastc_check::methods_of(&ty) {
            assert!(signatures.contains(&format!(r#""name":"{method}""#)), "{name}: {method}");
        }
    }
    for src in ["fn main() {\n x = [1, 2]\n y: [int] = x.take(1)\n print(y)\n}", "fn main() {\n x = \"hi\".bytes()\n y: str = x.to_str() catch \"\"\n print(y)\n}"] {
        let sf = fastc_syntax::SourceFile::new("test.fc", src);
        assert!(super::check_parsed(&sf, fastc_syntax::parser::parse_module(src)).is_ok(), "{src}");
    }
}

/// `fastc docs --openapi [version] app.fc`: the OpenAPI description of
/// the routes app.fc passes to `serve`, from checking it (ADR 0062
/// sections 4 and 5). Nothing is built or run, so no database is opened
/// and no secret read.
fn openapi(version: Option<&str>, file: &str) -> i32 {
    use fastc_check::openapi::{write, OpenApiVersion};
    let version = match version.map(OpenApiVersion::parse) {
        None => OpenApiVersion::ALL[0],
        Some(Some(v)) => v,
        Some(None) => {
            let known: Vec<&str> = OpenApiVersion::ALL.iter().map(|v| v.name()).collect();
            eprintln!("error: fastc writes OpenAPI {}, not {}", known.join(", "), version.unwrap_or_default());
            return 2;
        }
    };
    let (path, src) = match crate::read_source(file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let parsed = fastc_syntax::parser::parse_module(&src);
    let none = "help: describe a program that passes its routes to std.http's `serve`";
    let tables = match crate::module_cli::served(&path, &src, parsed) {
        None => {
            eprintln!("error: `{file}` imports nothing, so it serves no routes\n{none}");
            return 1;
        }
        Some(Err(code)) => return code,
        Some(Ok(tables)) => tables,
    };
    match tables.as_slice() {
        [] => {
            eprintln!("error: `{file}` doesn't pass routes to `serve`\n{none}");
            1
        }
        [Ok(api)] => {
            println!("{}", write(api, version, "API", "0.1.0"));
            0
        }
        [Err(why)] => {
            eprintln!("error: {why}");
            1
        }
        more => {
            eprintln!("error: `{file}` calls `serve` {} times\nhelp: describe each table with `openapi(routes, title: …)` instead", more.len());
            1
        }
    }
}
