//! Terminal styling is opt-in through terminal detection, never machine output.
use std::io::IsTerminal;

fn enabled(terminal: bool, no_color: bool, dumb: bool) -> bool {
    terminal && !no_color && !dumb
}

pub fn heading(text: &str) -> String {
    if enabled(std::io::stdout().is_terminal(), std::env::var_os("NO_COLOR").is_some(),
        std::env::var("TERM").is_ok_and(|v| v == "dumb")) {
        format!("\x1b[1;38;2;101;220;197m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

#[test]
fn terminal_color_policy() {
    assert!(enabled(true, false, false));
    assert!(!enabled(false, false, false));
    assert!(!enabled(true, true, false));
    assert!(!enabled(true, false, true));
}
