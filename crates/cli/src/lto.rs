//! Link-time optimization for large release builds (ADR 0104, NB-B):
//! whether a build of the generated C should use `-flto=auto`.

use std::env;
use std::process::{exit, Command};

use crate::{cc, Mode};

/// Bytes of the program's own function definitions in its C: the lines
/// from a definition's first line (at the margin, ending `) {`, not
/// `static` and not `main`) to its closing brace. Shims, types and the
/// runtime's headers are left out; they cost little to optimize.
fn function_bytes(c: &str) -> usize {
    let mut total = 0;
    let mut inside = false;
    for line in c.lines() {
        if !inside && line.ends_with(") {") && !line.starts_with([' ', '\t', '#', '}'])
            && !line.starts_with("static") && !line.starts_with("int main(") {
            inside = true;
        }
        if inside {
            total += line.len() + 1;
            if line == "}" {
                inside = false;
            }
        }
    }
    total
}

/// Function C from which link-time optimization builds faster than one
/// `cc` process (ADR 0104): measured slower or equal up to 0.5 MB, at
/// 1.8–2.8 MB 2.3–2.5× faster.
const LTO_MIN_FUNCTION_BYTES: usize = 1024 * 1024;

/// Whether a release build of `c` optimizes at link time: a GCC driver
/// (Clang's `-flto` is not spread over the cores the same way) and at
/// least [`LTO_MIN_FUNCTION_BYTES`] of the program's own C. Research
/// builds read `FASTC_LTO=on|off`.
pub(crate) fn lto_wanted(c: &str, mode: Mode) -> bool {
    if mode != Mode::Release {
        return false;
    }
    if cfg!(feature = "research-controls") {
        match env::var("FASTC_LTO").as_deref() {
            Ok("on") => return true,
            Ok("off") => return false,
            Ok(_) => { eprintln!("error: FASTC_LTO must be on or off"); exit(2); }
            Err(_) => {}
        }
    }
    function_bytes(c) >= LTO_MIN_FUNCTION_BYTES && driver_is_gcc()
}

/// Whether `cc --version` names the Free Software Foundation, as GCC's
/// does and Clang's (also when installed as `gcc`) doesn't.
fn driver_is_gcc() -> bool {
    Command::new(cc()).arg("--version").output()
        .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("Free Software Foundation"))
}

#[test]
fn function_bytes_count_only_the_programs_functions() {
    let c = "static inline int shim(int x) {\n    return x;\n}\ntypedef struct { int a; } T;\n\
int64_t sq_fn(int64_t x_0) {\n    return x_0 * x_0;\n}\nint main(void) {\n    return 0;\n}\n";
    let def = "int64_t sq_fn(int64_t x_0) {\n    return x_0 * x_0;\n}\n";
    assert_eq!(function_bytes(c), def.len());
    assert_eq!(function_bytes(&c.repeat(3)), 3 * def.len());
    assert!(!lto_wanted(c, Mode::Debug) && !lto_wanted(c, Mode::Fast));
}
