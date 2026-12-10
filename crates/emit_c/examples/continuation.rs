//! Opt-in research compiler: cargo run -p fastc_emit_c --example continuation -- input.fc
fn main() -> std::process::ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: continuation input.fc (writes generated C to stdout)");
        return std::process::ExitCode::FAILURE;
    };
    let result = std::fs::read_to_string(&path).map_err(|e| e.to_string())
        .and_then(|source| fastc_emit_c::continuation::pipeline::emit_source(&source, &path));
    match result {
        Ok(c) => { print!("{c}"); std::process::ExitCode::SUCCESS }
        Err(message) => { eprintln!("{message}"); std::process::ExitCode::FAILURE }
    }
}
