//! `fastc fmt`: rewrite, check or print formatted source.
use std::fs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormatOutput { Write, Check, Stdout }

fn fmt_args(args: &[String]) -> Result<(Vec<&str>, FormatOutput), &'static str> {
    let mut files = Vec::new();
    let mut mode = FormatOutput::Write;
    let mut positional = false;
    for arg in args {
        match arg.as_str() {
            "--" if !positional => positional = true,
            "--check" | "--stdout" if !positional => {
                if mode != FormatOutput::Write { return Err("conflicting format options"); }
                mode = if arg == "--check" { FormatOutput::Check } else { FormatOutput::Stdout };
            }
            option if !positional && option.starts_with('-') => return Err("unknown format option"),
            file => files.push(file),
        }
    }
    if files.is_empty() { return Err("fastc fmt needs at least one file"); }
    if mode == FormatOutput::Stdout && files.len() != 1 {
        return Err("--stdout requires exactly one file");
    }
    Ok((files, mode))
}

pub(super) fn cmd_fmt(args: &[String]) -> i32 {
    let (files, mode) = match fmt_args(args) {
        Ok(parsed) => parsed,
        Err(message) => { eprintln!("error: {message}"); return 2; }
    };
    let mut code = 0;
    for f in files {
        let (path, src) = match super::read_source(f) {
            Ok(x) => x,
            Err(c) => return c,
        };
        let out = fastc_syntax::fmt::format(&src);
        if mode == FormatOutput::Stdout {
            print!("{out}");
        } else if out != src {
            if mode == FormatOutput::Check {
                println!("{path}: would be reformatted");
                code = 1;
            } else if let Err(e) = fs::write(&path, out) {
                eprintln!("error: can't write {path}: {e}");
                return 1;
            }
        }
    }
    code
}

#[test]
fn format_argument_contract() {
    fn parse(args: &[&str]) -> Result<(Vec<String>, FormatOutput), &'static str> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        fmt_args(&args).map(|(files, mode)| (files.into_iter().map(str::to_owned).collect(), mode))
    }
    assert_eq!(parse(&["--stdout", "a.fc"]), Ok((vec!["a.fc".into()], FormatOutput::Stdout)));
    assert_eq!(parse(&["a.fc", "--check"]), Ok((vec!["a.fc".into()], FormatOutput::Check)));
    assert_eq!(parse(&["--", "-a.fc"]), Ok((vec!["-a.fc".into()], FormatOutput::Write)));
    for args in [&[][..], &["--stdout", "a.fc", "b.fc"][..], &["a.fc", "--chek"][..], &["a.fc", "--check", "--stdout"][..]] {
        assert!(parse(args).is_err(), "{args:?}");
    }
}
