//! Experimental classifier export; never executes or invokes the native toolchain.
use super::*;

fn arguments(args: &[String]) -> Option<(&str, &str)> {
    let [file, name] = args else { return None };
    let mut bytes = name.bytes();
    if file.is_empty() || file.starts_with('-') || name.len() > 256 ||
        !bytes.next().is_some_and(|c| c.is_ascii_alphabetic() || c == b'_') ||
        !bytes.all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        return None;
    }
    Some((file, name))
}

pub(super) fn run(args: &[String]) -> i32 {
    use std::io::Write;
    let Some((file, name)) = arguments(args) else {
        eprintln!("usage: fastc export-classifier <file> <name>");
        return 2;
    };
    let (path, src) = match read_source(file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let sf = SourceFile::new(path.clone(), src);
    let prog = match front_end(&sf) {
        Ok(p) => p,
        Err(d) => { report(&sf, &d); return 1; }
    };
    match fastc_emit_c::emit_classifier_export(&prog, &path, name) {
        Ok(c) => match std::io::stdout().lock().write_all(c.as_bytes()) {
            Ok(()) => 0,
            Err(e) => { eprintln!("error: export output: {e}"); 1 }
        },
        Err(e) => { eprintln!("error: classifier export rejected: {e:?}"); 1 }
    }
}

#[test]
fn argument_contract() {
    for (args, valid) in [
        (vec!["a.fc", "keyword"], true),
        (vec!["a.fc", "_x2"], true),
        (vec!["a.fc"], false),
        (vec!["a.fc", "x", "extra"], false),
        (vec!["a.fc", "x.y"], false),
        (vec!["a.fc", "2x"], false),
        (vec!["--help", "x"], false),
    ] {
        let args: Vec<String> = args.into_iter().map(str::to_owned).collect();
        assert_eq!(arguments(&args).is_some(), valid);
    }
}
