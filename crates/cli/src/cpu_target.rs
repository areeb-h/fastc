use std::{env, process::exit};

// Explicit deployment policy, independent of research optimization controls.
fn cpu_flag(value: &str, arch: &str) -> Result<Option<&'static str>, &'static str> {
    match (value, arch) {
        ("portable", _) => Ok(None),
        ("x86-64-v2", "x86_64") => Ok(Some("-march=x86-64-v2")),
        ("x86-64-v3", "x86_64") => Ok(Some("-march=x86-64-v3")),
        ("x86-64-v4", "x86_64") => Ok(Some("-march=x86-64-v4")),
        _ => Err("unsupported CPU target; use portable or an x86-64-v2/v3/v4 target on x86_64"),
    }
}

pub(super) fn target_cpu_flag() -> Option<&'static str> {
    let value = match env::var("FASTC_TARGET_CPU") {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => "portable".into(),
        Err(_) => { eprintln!("error: FASTC_TARGET_CPU must be UTF-8"); exit(2); }
    };
    cpu_flag(&value, env::consts::ARCH).unwrap_or_else(|reason| {
        eprintln!("error: FASTC_TARGET_CPU: {reason}");
        exit(2);
    })
}

#[test]
fn cpu_target_policy() {
    assert_eq!(cpu_flag("portable", "aarch64"), Ok(None));
    assert_eq!(cpu_flag("x86-64-v3", "x86_64"), Ok(Some("-march=x86-64-v3")));
    for invalid in ["", "native", "-ffast-math", "x86-64-v3 -O0"] {
        assert!(cpu_flag(invalid, "x86_64").is_err());
    }
    assert!(cpu_flag("x86-64-v3", "aarch64").is_err());
}

