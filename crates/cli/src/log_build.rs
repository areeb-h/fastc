//! What a build does with std.log (ADR 0063 section 6, "Slice 4 as
//! implemented"): the level below which calls are left out of the C, and
//! the defaults compiled in from the project's `[log]` table.
//!
//! Settings, lowest precedence first: std/log.c's defaults, `fastc.toml`'s
//! `[log]`, then the environment when the program runs. The build floor
//! is `fastc build --log`, else `[log] remove_below`; a call under it is
//! checked and then left out, so nothing at run time brings it back.
use super::project::{read_manifest, LogTable};
use std::sync::OnceLock;

/// std.log's levels, numbered as std/log.c numbers them.
pub(super) const LEVELS: [&str; 5] = ["debug", "info", "warn", "error", "off"];

static FLAG: OnceLock<i64> = OnceLock::new();
static PROJECT: OnceLock<Project> = OnceLock::new();

#[derive(Default)]
struct Project {
    floor: Option<i64>,
    defines: String,
}

pub(super) fn level_named(name: &str) -> Option<i64> {
    LEVELS.iter().position(|l| *l == name).map(|i| i as i64)
}

/// `fastc build --log warn`.
pub(super) fn set_flag(level: &str) -> Result<(), String> {
    let n = level_named(level).ok_or_else(|| format!("`--log {level}` isn't a level: write {}", LEVELS.join(", ")))?;
    FLAG.set(n).map_err(|_| "`--log` is given twice".to_string())
}

pub(super) fn floor() -> i64 {
    FLAG.get().copied().or(project().floor).unwrap_or(0)
}

pub(super) fn defaults() -> &'static str {
    &project().defines
}

/// The `[log]` table of the project's `fastc.toml` (see
/// `package_cli::settle_project`), the project
/// `fastc build` and `fastc run` build. One that's wrong stops the build.
fn project() -> &'static Project {
    PROJECT.get_or_init(|| {
        let path = super::package_cli::project_dir().join(super::package_cli::MANIFEST);
        if !path.is_file() {
            return Project::default();
        }
        let name = super::package_cli::project_file(super::package_cli::MANIFEST);
        let read = std::fs::read_to_string(&path).map_err(|e| format!("can't read {name}: {e}"))
            .and_then(|text| read_manifest(&text, &name));
        match read {
            Ok(m) => Project { floor: m.log.remove_below, defines: defines(&m.log) },
            Err(message) => {
                eprintln!("error: {message}");
                std::process::exit(1);
            }
        }
    })
}

/// std/log.c's `FASTC_LOG_CONF_*` for each setting the table gives.
fn defines(t: &LogTable) -> String {
    let mut out = String::new();
    if let Some(level) = &t.level {
        out.push_str(&format!("#define FASTC_LOG_CONF_LEVEL \"{level}\"\n"));
    }
    if let Some(format) = &t.format {
        out.push_str(&format!("#define FASTC_LOG_CONF_FORMAT \"{format}\"\n"));
    }
    for (name, value) in [("MAX_EVENT", t.max_event), ("MAX_FIELD", t.max_field), ("BUFFER", t.buffer)] {
        if let Some(n) = value {
            out.push_str(&format!("#define FASTC_LOG_CONF_{name} {n}\n"));
        }
    }
    out
}
