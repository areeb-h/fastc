//! The native build's side of C interop (ADR 0042): which libraries to
//! link, and what a failed compile means when the program calls C.

/// The libraries generated C asks to link: its leading `// fastc-link:`
/// lines. The names were checked when parsed; they are checked again here
/// because the C may come from the cache.
pub(super) fn c_links(c: &str) -> Vec<&str> {
    header_lines(c, "// fastc-link: ")
        .filter(|lib| !lib.is_empty() && !lib.starts_with('-')
            && lib.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+.-".contains(&b)))
        .collect()
}

/// A C function the program declares: its name, header and `path:line`.
struct Declared<'a> {
    name: &'a str,
    header: &'a str,
    at: &'a str,
}

fn header_lines<'a>(c: &'a str, prefix: &'a str) -> impl Iterator<Item = &'a str> {
    c.lines().take_while(|l| l.starts_with("// fastc-")).filter_map(move |l| l.strip_prefix(prefix))
}

fn declared(c: &str) -> Vec<Declared<'_>> {
    header_lines(c, "// fastc-extern: ").filter_map(|l| {
        let (name, rest) = l.split_once(' ')?;
        let (header, at) = rest.split_once(' ')?;
        Some(Declared { name, header, at })
    }).collect()
}

/// fastc diagnostics for a C compiler failure caused by an `extern`
/// declaration, a missing header or a missing library; None when the
/// failure is something else, which is then a fastc bug.
pub(super) fn explain(c: &str, stderr: &str) -> Option<Vec<String>> {
    let decls = declared(c);
    let links = c_links(c);
    if decls.is_empty() && links.is_empty() {
        return None;
    }
    let mut found = Vec::new();
    let mut push = |message: String, at: Option<&str>, help: &str| {
        let mut text = format!("error: {message}");
        if let Some(at) = at { text.push_str(&format!("\n --> {at}")); }
        if !help.is_empty() { text.push_str(&format!("\nhelp: {help}")); }
        if !found.contains(&text) { found.push(text); }
    };
    for line in stderr.lines() {
        if line.contains("fatal error") {
            if let Some(d) = decls.iter().find(|d| line.contains(d.header)) {
                push(format!("the header {} wasn't found", d.header), Some(d.at),
                    "install the library's development package, which provides its headers");
                continue;
            }
        }
        if let Some(name) = line.split("fastc-extern-check:").nth(1).and_then(|rest| rest.split(':').next()) {
            if let Some(d) = decls.iter().find(|d| d.name == name) {
                push(format!("the declaration of `{}` doesn't match {}", d.name, d.header), Some(d.at),
                    "check each parameter's and the result's C type against the header (c_int is C's int, size_t is size_t)");
                continue;
            }
        }
        if line.contains("undeclared") || line.contains("implicit declaration") {
            if let Some(d) = decls.iter().find(|d| line.contains(&format!("'{}'", d.name)) || line.contains(&format!("‘{}’", d.name))) {
                push(format!("{} doesn't declare `{}`", d.header, d.name), Some(d.at),
                    "check the function's name, and that this header is the one that declares it");
                continue;
            }
        }
        if let Some(lib) = links.iter().find(|lib| line.contains(&format!("-l{lib}")) && (line.contains("cannot find") || line.contains("not found"))) {
            push(format!("the library `{lib}` wasn't found"), None, "install the library, or check the name in `link`");
            continue;
        }
        if line.contains("undefined reference") || line.contains("Undefined symbols") {
            if let Some(d) = decls.iter().find(|d| line.contains(&format!("`{}'", d.name)) || line.contains(&format!("_{}", d.name))) {
                push(format!("no linked library provides `{}`", d.name), Some(d.at),
                    "add the library that defines it to the extern block: `link \"name\"`");
            }
        }
    }
    (!found.is_empty()).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: &str = "// fastc-link: m\n// fastc-extern: cbrt math.h app.fc:6\n// fastc-extern: nosuch stdlib.h app.fc:9\n#include <math.h>\n";

    #[test]
    fn links_come_from_leading_lines_only() {
        assert_eq!(c_links(C), ["m"]);
        assert!(c_links("int x;\n// fastc-link: evil\n").is_empty());
        assert!(c_links("// fastc-link: -fplugin=x\n").is_empty());
    }

    #[test]
    fn compiler_errors_become_located_diagnostics() {
        let gcc = "fastc-extern-check:cbrt:1:28: error: initialization of 'long int (*)(long int)' from incompatible pointer type\n";
        assert_eq!(explain(C, gcc).unwrap()[0], "error: the declaration of `cbrt` doesn't match math.h\n --> app.fc:6\nhelp: check each parameter's and the result's C type against the header (c_int is C's int, size_t is size_t)");
        let clang = "x.c:7:34: error: use of undeclared identifier 'nosuch'\n";
        assert!(explain(C, clang).unwrap()[0].starts_with("error: stdlib.h doesn't declare `nosuch`\n --> app.fc:9"));
        let missing = "x.c:4:10: fatal error: math.h: No such file or directory\n";
        assert!(explain(C, missing).unwrap()[0].starts_with("error: the header math.h wasn't found"));
        let ld = "/usr/bin/ld: cannot find -lm: No such file or directory\n";
        assert!(explain(C, ld).unwrap()[0].starts_with("error: the library `m` wasn't found"));
        assert!(explain(C, "x.c:9: error: something else\n").is_none());
        assert!(explain("int main;\n", "error\n").is_none());
    }
}
