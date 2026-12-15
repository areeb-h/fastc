//! The engine seam (ADR 0083 Revision 4): the checker reaches a block's
//! database's engine, not SQLite by name. PostgreSQL's manifest entry is
//! still refused (ADR 0084), so this test sets a PostgreSQL `main`
//! directly: its blocks get `$N` parameters and PostgreSQL's refusals.
use fastc_check::check_modules;
use fastc_data::project::{build, set, Databases};
use fastc_syntax::module_graph::GraphLimits;
use fastc_syntax::module_loader::{load, LoadLimits};

fn checked(name: &str, source: &str) -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!("fastc-engine-seam-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.fc"), source).unwrap();
    let limits = LoadLimits { graph: GraphLimits { nodes: 64, edges: 256, depth: 16 }, source_bytes: 1 << 24 };
    let graph = load(&dir, std::path::Path::new("app.fc"), limits).unwrap();
    let result = check_modules(&graph).map(|p| format!("{p:?}"))
        .map_err(|e| format!("{:?}", e.iter().map(|d| &d.diagnostic).collect::<Vec<_>>()));
    let _ = std::fs::remove_dir_all(&dir);
    result
}

#[test]
fn a_postgres_database_gets_its_engines_parameters_and_refusals() {
    let pg = fastc_data::engine("postgres").unwrap();
    set(Databases { list: vec![build("main", pg, Vec::new(), None, false).unwrap()], declared: true });
    let block = |sql: &str| format!("import std.sqlite.{{Db, run}}\n\nfn work(db: Db, title: str, id: int) {{\n    db.run(sql {{ {sql} }}) catch _ {{\n        return\n    }}\n}}\n\nfn main() {{}}\n");
    let ok = checked("update", &block("UPDATE books SET title = $title WHERE id = $id")).unwrap();
    assert!(ok.contains("UPDATE books SET title = $1 WHERE id = $2"), "{ok}");
    let refused = checked("session", &block("SET SESSION role = admin")).unwrap_err();
    assert!(refused.contains("leak to the pool"), "{refused}");
    // Written in PostgreSQL's own parameter form, refused as PostgreSQL's.
    let native = checked("native", &block("SELECT $1")).unwrap_err();
    assert!(native.contains("is PostgreSQL's own parameter form"), "{native}");
}
