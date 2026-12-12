//! Restricted native export generation. No foreign ownership escapes.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportError { Missing, Ambiguous, Unproven }

/// Generate a complete C translation unit with one versioned ASCII classifier
/// export. The caller owns runtime lifecycle and foreign pointer validity.
/// The proof is recomputed on the exact HIR used for emission.
pub fn emit_classifier_export(
    prog: &HProgram, path: &str, name: &str,
) -> Result<String, ExportError> {
    let mut matches = prog.fns.iter().enumerate().filter(|(_, f)| f.name == name);
    let (index, function) = matches.next().ok_or(ExportError::Missing)?;
    if matches.next().is_some() { return Err(ExportError::Ambiguous); }
    let decisions = string_match::read_only_decisions(prog);
    if !decisions.get(index).copied().is_some_and(string_match::ViewDecision::eligible) {
        return Err(ExportError::Unproven);
    }
    let symbol = fn_name(function);
    let mut c = emit_with_options(prog, path, EmitOptions {
        string_match: true, ..EmitOptions::default()
    });
    // Rename only the generated entry point, not arbitrary user text.
    // The macro applies to the complete translation unit; user symbols
    // are emitted with backend-specific names.
    c.insert_str(0, "#define main fc_export_unused_main\n");
    c.push_str("\n#undef main\n");
    let _ = writeln!(c, r#"
uint32_t fc_abi_version(void) {{ return 1u; }}
void fc_abi_init(void) {{ fc_rt_init(true); }}
int fc_abi_finish(void) {{ return fc_rt_finish(0); }}
int32_t fc_abi_keyword(const uint8_t *input, size_t length, int64_t *result) {{
    if (!result || (!input && length)) return 1;
    if (length > 4096) return 2;
    for (size_t i = 0; i < length; ++i)
        if (input[i] > 127) return 1;
    FcStr view = {{ {{ -1 }}, length, length ? (const char *)input : "", 0, NULL }};
    *result = {symbol}(&view);
    return 0;
}}
"#);
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn checked(source: &str) -> HProgram {
        let file = fastc_syntax::SourceFile::new("export.fc", source.to_owned());
        let (ast, errors) = fastc_syntax::parse(source);
        assert!(errors.is_empty(), "{errors:?}");
        fastc_check::check(&ast, &file).expect("valid source")
    }
    #[test]
    fn exports_only_proven_classifier_chains() {
        let p = checked("fn classify(s: str) -> int = match s {\n\"a\" => 1\n_ => 0\n}\nfn forward(s: str) -> int = classify(s)\nfn main() {}\n");
        let c = emit_classifier_export(&p, "export.fc", "forward").unwrap();
        assert!(c.contains("fc_abi_keyword("));
        assert!(c.contains("FcStr view"));
        assert!(c.contains("verified literal string match"));
        assert_eq!(emit_classifier_export(&p, "export.fc", "missing"), Err(ExportError::Missing));
        assert_eq!(emit_classifier_export(&p, "export.fc", "main"), Err(ExportError::Unproven));
    }
    #[test]
    fn rejects_effects_and_escaping_results() {
        let p = checked("fn escape(s: str) -> str = s\nfn effect(s: str) -> int {\nprint(s)\nreturn 0\n}\nfn main() {}\n");
        for name in ["escape", "effect"] {
            assert_eq!(emit_classifier_export(&p, "export.fc", name), Err(ExportError::Unproven));
        }
    }
}
