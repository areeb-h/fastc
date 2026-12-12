//! Editor buffer checking without writing source files.
use std::io::{self, Read};

fn read_buffer(input: impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    input.take(super::SOURCE_LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > super::SOURCE_LIMIT {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "source exceeds 8 MiB"));
    }
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub(super) fn run(args: &[String]) -> i32 {
    let [path] = args else {
        println!(r#"{{"schema_version":1,"status":"invocation_error","diagnostics":[],"error_code":"FC_INVALID_CHECK_ARGUMENTS"}}"#);
        return 2;
    };
    let Ok(source) = read_buffer(io::stdin().lock()) else {
        println!(r#"{{"schema_version":1,"status":"io_error","diagnostics":[],"error_code":"FC_SOURCE_READ_FAILED"}}"#);
        return 3;
    };
    let mut parsed = fastc_syntax::parser::parse_module(&source);
    fastc_syntax::testing::include(&mut parsed.0);
    if super::has_modules(&parsed) {
        return super::module_cli::diagnostic_json(path, &source, true, parsed, false).unwrap_or(2);
    }
    let sf = fastc_syntax::SourceFile::new(path.clone(), source);
    let (ast, _, mut diagnostics) = parsed;
    if diagnostics.is_empty() {
        diagnostics = fastc_check::validate_source(&ast, &sf).err().unwrap_or_default();
    }
    println!(r#"{{"schema_version":1,"status":"{}","diagnostics":{}}}"#,
        if diagnostics.is_empty() { "ok" } else { "source_error" }, sf.to_json(&diagnostics));
    i32::from(!diagnostics.is_empty())
}

#[test]
fn buffer_input_is_bounded_and_utf8() {
    assert_eq!(read_buffer(&b"fn main() {}"[..]).unwrap(), "fn main() {}");
    assert!(read_buffer(&[255u8][..]).is_err());
    assert!(read_buffer(io::repeat(b'a').take(super::SOURCE_LIMIT as u64 + 1)).is_err());
}
