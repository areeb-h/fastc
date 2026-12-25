//! Name resolution and type checking: AST -> typed HIR.
//!
//! Rules enforced here (design.md §2–§4):
//!   - `x = v` declares, or assigns to a `mut` binding; assigning to an
//!     immutable binding is an error (no accidental shadowing)
//!   - unused bindings are errors (`_name` opts out)
//!   - conditions must be bool (no truthiness); no implicit int/float mixing
//!   - top-level functions resolve in any order
//!
//! Diagnostics name the fix; suggestions are within one edit or from a table
//! of other languages' spellings, never a guess.

pub mod analysis;
pub mod profile;
#[doc(hidden)]
pub mod selfhost;
pub mod route_pattern;
pub mod route_table;
pub mod effects;
pub mod continuation_plan;
pub mod suspension;
pub mod hir;
pub mod ownership;
pub mod symbolic;
pub mod semantic;
pub mod semantic_workspace;
mod decimal;
mod periodic_pipeline;
mod slots;
mod polynomial;
pub mod visit;

mod interface_key;
pub use interface_key::{function_interface_key, function_interface_keys, semantic_changes, SemanticChange, SemanticSnapshot};
mod module_indices;
pub use module_indices::{nominal_identities, NominalIdentity};
mod module_check;
pub use module_check::{validate_modules, check_modules, check_modules_for_symbols, declared_modules, scalar_exports, execution_exports, ExecutionExport, function_exports, FunctionExport, ModuleDiagnostic, ScalarExport};
mod args;
mod call;
pub mod defunc;
pub use call::{methods_of, simple_method_result, mutation_signature};
mod expr;
mod generic;
mod guard;
mod overload;
mod interface;
pub mod operator;
pub mod api;
mod log;
pub mod openapi;
mod route;
mod route_clash;
mod derive;
mod json_options;
mod fail;
mod lambda;
pub use lambda::each_signature;
mod map;
mod sort;
mod extern_fn;
mod qualified;
mod constant;
mod signatures;
pub use map::map_signature;
mod matching;
mod block;
mod scratch;
mod task_builtins;
mod par;
pub mod par_lift;
mod task_dispatch;
mod byte_order;
pub mod layout;
mod builtins;
pub mod linear;
mod record;
mod region;
mod report;
mod sealed;
mod predicate;
mod sql_block;
mod table;
mod transaction;
mod specialize;
mod stmt;
mod text;
pub use text::text_signature;
mod types;
mod viewer;
mod unpack;
mod tuple_assign;
mod property;
mod rows;
mod unread;
mod uuid_literal;
mod unit_args;

use std::collections::{HashMap, HashSet};

use fastc_syntax::ast::{self, BinOp, Expr, ExprKind, FnBody, Stmt, StmtKind, StrPart, TypeExpr, UnOp};
use fastc_syntax::diag::near_match;
use fastc_syntax::{Diagnostic, SourceFile, Span};
use hir::*;
use stmt::{block_leaves, block_returns};

/// Types every program has, declared in fastc: the errors that builtin
/// methods fail with.
const PRELUDE: &str = "type InvalidUtf8(at: int)\n";

/// How many types every program has before its own (`InvalidUtf8`):
/// the first entries of `HProgram::types`.
pub fn prelude_type_count() -> usize {
    fastc_syntax::parse(PRELUDE).0.types.len()
}

pub fn check(prog: &ast::Program, file: &SourceFile) -> Result<HProgram, Vec<Diagnostic>> {
    check_source(prog, file, true)
}

/// Validate source without requiring an executable entry point.
pub fn validate_source(prog: &ast::Program, file: &SourceFile) -> Result<(), Vec<Diagnostic>> {
    check_source(prog, file, false).map(|_| ())
}

/// A checker for one file with every declaration collected: types,
/// signatures, externs, predicates, std's marked declarations and
/// defaults, before any body is checked. `check_source` and the
/// self-hosting dump (`selfhost.rs`) both start here.
fn collected<'a>(prog: &ast::Program, files: &'a [&'a SourceFile]) -> Checker<'a> {
    let mut c = Checker {
        files,
        diagnostic_files: Vec::new(),
        current_module: 0,
        slots: Default::default(),
        rows_for: false,
        through_tables: Vec::new(),
        sql: Default::default(),
        sigs: Vec::new(),
        fn_names: prog.fns.iter().map(|f| f.name.clone()).collect(),
        grew: false,
        fn_index: HashMap::new(),
        modules: HashMap::new(),
        consts: Vec::new(),
        const_index: HashMap::new(),
        externs: Vec::new(),
        extern_index: HashMap::new(),
        handles: Vec::new(),
        links: Vec::new(),
        type_ids: HashMap::new(),
        ctors: HashMap::new(),
        type_names: Vec::new(),
        type_c: Vec::new(),
        type_drop: Vec::new(),
        type_sum: Vec::new(),
        type_access: Vec::new(),
        type_without: Vec::new(),
        type_literal: HashSet::new(),
        known_fns: HashMap::new(),
        known_idx: HashMap::new(),
        known_in: HashMap::new(),
        known_std: HashMap::new(),
        known_types: HashMap::new(),
        operations: HashMap::new(),
        api_docs: Vec::new(),
        log_events: HashMap::new(),
        log_sites: Vec::new(),
        types: Vec::new(),
        map_keys: Vec::new(),
        param_defaults: HashMap::new(),
        field_defaults: HashMap::new(),
        type_methods: HashMap::new(),
        type_params: Vec::new(),
        instances: generic::Instances::default(),
        unit_calls: Vec::new(),
        type_generics: Vec::new(),
        overloads: HashMap::new(),
        type_iface: Vec::new(),
        type_modules: Vec::new(),
        std_modules: Vec::new(),
        json_shapes: HashMap::new(),
        ifaces: HashMap::new(),
        impls: HashMap::new(),
        module_fns: Vec::new(),
        pending_conformance: Some(Vec::new()),
        type_error_params: Vec::new(),
        pending_error_args: Vec::new(),
        handle_methods: HashMap::new(),
        diags: Vec::new(),
    };
    let (prelude, _) = fastc_syntax::parse(PRELUDE);
    let types = prelude.types.into_iter().chain(prog.types.iter().cloned()).collect();
    c.collect_handles(prog, 0);
    c.collect_types(&ast::Program { fns: Vec::new(), types, externs: Vec::new(), tests: Vec::new(), views: Vec::new(), database: None, predicates: Vec::new(), consts: Vec::new() });
    c.database_default(0, &prog.database);
    c.collect(prog);
    c.collect_externs(prog, 0);
    c.collect_predicates(0, &prog.predicates);
    c.file_constants(prog);
    let index = c.fn_index.clone();
    let type_ids = c.type_ids.clone();
    c.module_fns = vec![c.fn_index.clone()];
    c.check_pending_conformance();
    let marked = builtins::Declared { module: 0, std: None, fns: prog.fns.iter().enumerate().collect(),
        types: prog.types.iter().filter_map(|t| type_ids.get(&t.name).map(|&id| (id, t))).collect() };
    c.resolve_builtins(&[marked]);
    c.link_defaults(prog.fns.iter().enumerate().map(|(i, f)| (i, f, 0)),
        prog.types.iter().filter_map(|t| type_ids.get(&t.name).map(|&id| (id, t, 0))),
        |_, name| index.get(name).copied());
    c
}

fn check_source(prog: &ast::Program, file: &SourceFile, require_main: bool) -> Result<HProgram, Vec<Diagnostic>> {
    let collecting = profile::phase("check.collect");
    let files = [file];
    let mut c = collected(prog, &files);
    drop(collecting);
    let fns = c.bodies(prog);
    for (i, f) in prog.fns.iter().enumerate() {
        let sig = &c.sigs[i];
        if sig.infer && sig.errs.as_ref().is_some_and(|e| e.is_empty())
            && !fastc_syntax::testing::is_test_function(&f.name) && c.fn_index.get(&f.name) == Some(&i) {
            let span = f.fails.as_ref().map(|x| x.span).unwrap_or(f.name_span);
            c.err(span, format!("`{}` never fails", f.name), "remove the `fails` contract");
        }
    }
    let main = match c.fn_index.get("main") {
        Some(&i) => {
            c.check_main_signature(i, prog.fns[i].name_span);
            i
        }
        None => {
            if require_main { c.no_main(); }
            0
        }
    };
    let mut fns = fns;
    c.check_route_tables(&fns);
    let served = c.write_api(&mut fns);
    c.name_overloads(&mut fns);
    let roots = prog.fns.iter().enumerate()
        .filter(|&(i, f)| i == main && c.fn_index.contains_key("main") || fastc_syntax::testing::is_test_function(&f.name));
    let unshown_errors = c.unshown_errors(&fns, roots.map(|(i, _)| (i, 0)).collect::<Vec<_>>());
    let fns = if c.diags.is_empty() {
        let _p = profile::phase("check.generic");
        let templates: Vec<bool> = c.sigs.iter().map(|s| !s.generics.is_empty()).collect();
        let base = templates.len();
        match generic::instantiate(fns, &templates, std::mem::take(&mut c.instances), &c.impls, None) {
            Ok(_) if types::take_too_large() => {
                c.err(prog.fns.get(main).map(|f| f.name_span).unwrap_or_default(), format!("a copy of a generic function here has a value whose type is too large: more than {} parts", types::TYPE_PARTS_LIMIT),
                    "name the parts with a record type, `type Pair(a: …, b: …)`, or hold repeated parts in an array");
                Vec::new()
            }
            Ok(fns) if c.refuse_large_copies(&fns[base.min(fns.len())..], prog.fns.get(main).map(|f| f.name_span).unwrap_or_default()) => Vec::new(),
            Ok(mut fns) => {
                c.refuse_kept_unit(&fns, base);
                let made = generic::concrete_types(&mut fns, &mut c.types);
                if c.refuse_type_copies(made, &prog.types, prog.fns.get(main).map(|f| f.name_span).unwrap_or_default()) { Vec::new() } else { fns }
            }
            Err(generic::Refused::Endless(i)) => {
                let f = &prog.fns[i];
                c.err(f.name_span, format!("copying `{}` never ends: each copy needs a new type", f.name), "call it with the same type parameters it was given");
                Vec::new()
            }
            Err(generic::Refused::TooLarge(i)) => {
                let f = &prog.fns[i];
                c.err(f.name_span, types::copies_too_large(&f.name), types::COPIES_TOO_LARGE_HELP);
                Vec::new()
            }
        }
    } else {
        fns
    };
    let fns = if c.diags.is_empty() {
        let _p = profile::phase("check.specialize");
        match specialize::run(fns) {
            Ok(fns) => fns,
            Err(i) => {
                let f = prog.fns.get(i).unwrap_or(&prog.fns[main]);
                c.err(f.name_span, format!("specializing `{}` never ends: each call passes it a new function", f.name), "pass the function parameter on unchanged");
                Vec::new()
            }
        }
    } else {
        fns
    };
    if c.diags.is_empty() {
        c.record_layouts();
        let sites: Vec<constant::ConstSite<'_>> = prog.consts.iter().map(|k| (0, k)).collect();
        let constants = c.hir_constants(&sites);
        let decls: Vec<(usize, &ast::FnDecl)> = prog.fns.iter().map(|f| (0, f)).collect();
        let generics = c.hir_generics(&decls);
        let declared = c.sigs.len();
        let mut program = HProgram { fns, types: c.types, main, externs: c.externs, handles: c.handles, links: c.links, shims: Vec::new(), served, log_events: c.log_sites, databases: sql_block::database_facts(&c.sql.statements), predicates: crate::predicate::predicate_facts(&c.sql.predicates), tables: crate::table::table_facts(&c.sql.tables), statements: c.sql.statements, unshown_errors, constants, generics, declared };
        if let Err(refused) = par_lift::run(&mut program) {
            return Err(refused.into_iter().map(|r| Diagnostic::new(r.site.span, r.message).help(r.help)).collect());
        }
        let defunctionalizing = profile::phase("check.defunc");
        if let Err(refused) = defunc::run(&mut program) {
            return Err(refused.into_iter().map(|r| Diagnostic::new(r.site.span, r.message).help(r.help)).collect());
        }
        drop(defunctionalizing);
        let _refusals = profile::phase("check.refusals");
        let handlers = effects::ui_handler_violations(&program);
        if !handlers.is_empty() {
            return Err(handlers.into_iter().map(|(name, why)| {
                let span = prog.fns.iter().find(|f| f.name == name).map_or(prog.fns[main].name_span, |f| f.name_span);
                ui_handler_diagnostic(&name, span, why)
            }).collect());
        }
        let mut refused = ownership::borrow_refusals(&program);
        refused.extend(region::refusals(&program));
        refused.extend(linear::refusals(&program));
        if !refused.is_empty() {
            return Err(refused.into_iter().map(|r| Diagnostic::new(r.site.span, r.message).help(r.help)).collect());
        }
        let mut sync = vec![false; program.fns.len()];
        for (i, f) in prog.fns.iter().enumerate() { sync[i] = f.synchronous; }
        if !sync.iter().any(|&contract| contract) { return Ok(program); }
        let seeds = crate::suspension::seeds(&program);
        let violations = effects::suspension_contract_violations(&program, &seeds, &sync).unwrap();
        if violations.is_empty() { Ok(program) } else {
            Err(violations.into_iter().map(|i| Diagnostic::new(prog.fns[i].name_span,
                "sync function may suspend").help(crate::suspension::contract_help(&program, i))).collect())
        }
    } else {
        c.diags.sort_by_key(|d| d.span.start);
        Err(c.diags)
    }
}

/// A view's event handler, or a client view, that may do more than compute
/// markup and new state.
pub(crate) fn ui_handler_diagnostic(name: &str, span: fastc_syntax::Span, why: &str) -> Diagnostic {
    if name.starts_with(effects::UI_CLIENT_PREFIX) {
        return Diagnostic::new(span, format!("this client view runs in the browser, but {why}"))
            .help("a client view may only compute its markup and state; render data from the server through a server view's parameters");
    }
    Diagnostic::new(span, format!("this event handler runs on a GET request, but {why}"))
        .help("handlers may only compute new view state; perform changes to stored data in a server action")
}

struct Sig {
    params: Vec<(String, Ty)>,
    /// The ok value.
    ret: Ty,
    /// The errors it can fail with (sorted by type id), if it can fail.
    errs: Option<Vec<Ty>>,
    /// The error set is inferred from the body (`-> T fails`).
    infer: bool,
    /// `fn first[T]`: its type parameters (ADR 0058).
    generics: Vec<TyParam>,
    /// Which parameters are `mut` (ADR 0073): the argument is the
    /// caller's variable, changed in place.
    muts: Vec<bool>,
}

/// A type that must satisfy a parameter's interfaces: (type, parameter,
/// owner, where, module).
type PendingConformance = (Ty, TyParam, String, Span, usize);

struct Checker<'a> {
    files: &'a [&'a SourceFile],
    // Parallel provenance for diagnostics, including repeated inference rounds.
    diagnostic_files: Vec<usize>,
    current_module: usize,
    /// The slots values of each type hold in place (`slots.rs`).
    slots: slots::Slots,
    /// Set while a `for` checks its iterable, the one place a call to
    /// std.sqlite's `rows` is allowed (ADR 0083 section 10).
    rows_for: bool,
    /// Tables checked as `through`'s, by the route type they were given
    /// and the state of the table `through` makes, which is the one written.
    through_tables: Vec<(Ty, Ty)>,
    /// What `sql` blocks told the checker, and the statements for
    /// `fastc explain sql` (ADR 0083 DB3).
    sql: sql_block::SqlState,
    sigs: Vec<Sig>,
    fn_names: Vec<String>,
    /// An inferred error set grew during this round of checking.
    grew: bool,
    fn_index: HashMap<String, usize>,
    /// C functions from `extern` blocks, and the ones in scope by name.
    externs: Vec<HExtern>,
    extern_index: HashMap<String, usize>,
    handles: Vec<HHandle>,
    links: Vec<String>,
    /// Imported modules by the name they're reached through (`shapes` for
    /// `import geo.shapes`): what `shapes.x` can name.
    modules: HashMap<String, ModuleScope>,
    /// Every module's constants, computed (ADR 0116): a use's literal and
    /// type, None for one that couldn't be computed.
    consts: Vec<Option<(HExprKind, Ty)>>,
    /// The constants visible here by a bare name -> index into `consts`.
    const_index: HashMap<String, usize>,
    /// Type name -> index into `types`.
    type_ids: HashMap<String, usize>,
    /// Constructor name (a record's name, or a variant's) -> (type, tag).
    ctors: HashMap<String, (usize, usize)>,
    // Known before `types` is filled, since field types refer to them.
    type_names: Vec<String>,
    /// Each type's C identifier stem: its name, made unique across modules.
    type_c: Vec<String>,
    type_drop: Vec<bool>,
    type_sum: Vec<bool>,
    /// Each type's `sealed` and `opaque` (ADR 0062).
    type_access: Vec<ast::Access>,
    /// The constraints each type declares `without(…)` (ADR 0062).
    type_without: Vec<u8>,
    /// Types marked `literal` (ADR 0062 section 3).
    type_literal: HashSet<usize>,
    /// std's marked declarations by identity (ADR 0062 section 4).
    known_fns: HashMap<usize, builtins::Known>,
    known_idx: HashMap<builtins::Known, usize>,
    /// Each module's own, for what every database engine declares
    /// (std.sqlite's and std.postgres's `from_row`, ADR 0084 PG1).
    known_in: HashMap<(builtins::Known, usize), usize>,
    /// The std module (`"sqlite"`, `"postgres"`) each known function is
    /// registered in.
    known_std: HashMap<usize, &'static str>,
    known_types: HashMap<builtins::KnownType, usize>,
    /// Each checked route's operation, by the site of the call making it.
    operations: HashMap<(usize, u32, u32), api::Operation>,
    /// The documents `openapi(…)` asks for, written once tables are known.
    api_docs: Vec<api::Wanted>,
    /// Each log event's fields, by module and name, with where it was
    /// first written (ADR 0063 section 4).
    log_events: HashMap<(String, String), log::Schema>,
    log_sites: Vec<LogEvent>,
    types: Vec<HType>,
    /// Map key types met before every type was declared (see `map_key`).
    map_keys: Vec<(Ty, Span, usize)>,
    /// (function, parameter) and (type, variant, field) to the hidden
    /// function giving the default (ADR 0055).
    param_defaults: HashMap<(usize, usize), usize>,
    field_defaults: HashMap<(usize, usize, usize), usize>,
    /// The exported functions of the module declaring each type and each
    /// handle: methods of values of those types, imported or not (ADR 0055).
    type_methods: HashMap<usize, HashMap<String, usize>>,
    /// The type parameters in scope: the generic function being declared
    /// or checked (ADR 0058).
    type_params: Vec<TyParam>,
    /// Calls to generic functions, each a reserved function number.
    instances: generic::Instances,
    /// Calls choosing nothing for a type parameter (unit_args.rs).
    unit_calls: Vec<unit_args::UnitCall>,
    /// Each type's type parameters; none for a type that isn't generic.
    type_generics: Vec<Vec<TyParam>>,
    /// Functions of one module sharing a name, by the one the name finds:
    /// all of them, each for a different first-parameter type (ADR 0058).
    overloads: HashMap<usize, Vec<usize>>,
    /// Which types are interfaces, known before any type is resolved.
    type_iface: Vec<bool>,
    /// The module declaring each type.
    type_modules: Vec<usize>,
    /// Which modules are std's.
    std_modules: Vec<bool>,
    /// Types with a `json(…)` clause: their keys and options (ADR 0060).
    json_shapes: HashMap<usize, json_options::JsonShape>,
    /// Each interface's functions, by its type number.
    ifaces: HashMap<usize, interface::Iface>,
    /// The functions types satisfy interfaces with.
    impls: generic::Impls,
    /// Each module's own functions, where an interface's are looked for.
    module_fns: Vec<HashMap<String, usize>>,
    /// Types named in declarations that must satisfy interfaces, checked
    /// once every function is known: (type, parameter, owner, where, module).
    /// `None` once they are, when a type named in a body is checked at once.
    pending_conformance: Option<Vec<PendingConformance>>,
    /// For each type, which of its type parameters stand for a set of
    /// errors (ADR 0058 slice 4), known once its fields are.
    type_error_params: Vec<Vec<bool>>,
    /// Type arguments given before the fields were known, to a parameter
    /// that may stand for errors: (type, parameter, argument, where, module).
    pending_error_args: Vec<(usize, usize, Ty, Span, usize)>,
    handle_methods: HashMap<usize, HashMap<String, usize>>,
    diags: Vec<Diagnostic>,
}

/// What an imported module exports, for names written `module.x`.
#[derive(Clone, Debug, Default)]
pub(crate) struct ModuleScope {
    /// The module's path as imported: `geo.shapes`.
    pub(crate) path: String,
    /// Its file, as messages name it (`geo/shapes.fc`).
    pub(crate) file: String,
    pub(crate) fns: HashMap<String, usize>,
    pub(crate) types: HashMap<String, usize>,
    /// The constructors of its exported types: (type, tag).
    pub(crate) ctors: HashMap<String, (usize, usize)>,
    /// Its definitions that aren't exported, for "exists but isn't exported".
    pub(crate) private: Vec<String>,
    /// Its exported constants (ADR 0116), into `Checker::consts`.
    pub(crate) consts: HashMap<String, usize>,
}

struct LocalInfo {
    name: String,
    ty: Ty,
    kind: LocalKind,
    mutable: bool,
    used: bool,
    span: Span,
    /// The field it was bound from, in a variant or record pattern:
    /// `message` in `Constraint(message)` or `Constraint(message: m)`.
    field: Option<String>,
}

struct FnCx {
    locals: Vec<LocalInfo>,
    scopes: Vec<Vec<LocalId>>,
    /// The function being checked.
    index: usize,
    ret: Ty,
    loops: usize,
    /// For each lambda being checked, inside out: its first local.
    lambdas: Vec<LocalId>,
    /// Beside `lambdas`: the errors each may fail with, when it was made
    /// for a failing function type (ADR 0054).
    lambda_errs: Vec<Option<LambdaErrs>>,
    /// The first local of each std.par work function being checked.
    par_lambdas: Vec<LocalId>,
    /// Function values computed once before the expression being checked,
    /// for the calls through them passed to a function parameter.
    hoisted: Vec<(LocalId, HExpr)>,
    /// The span of the expression a statement is made of, while it is
    /// checked: a `match` there is a statement, its values unused.
    statement_at: Option<Span>,
    /// The `transaction` blocks being checked, innermost last (ADR 0083
    /// section 8).
    transactions: Vec<transaction::TxScope>,
    /// Names read for another field than a transaction's handle.
    unrelated: Vec<Span>,
    /// The call an `assert … fails` catches, while it is checked: it must
    /// be a call that can fail (ADR 0093 T2).
    must_fail: Option<Span>,
}

/// The errors a lambda may fail with: its function type's, or, when its
/// errors decide a type parameter (ADR 0058), any its body fails with.
struct LambdaErrs {
    errs: Vec<Ty>,
    open: bool,
}

impl FnCx {
    /// The errors the innermost lambda may fail with, when it may fail.
    fn failing_lambda(&self) -> Option<&LambdaErrs> {
        self.lambda_errs.last().and_then(|e| e.as_ref())
    }
}

use fastc_syntax::module_symbols::BUILTIN_FUNCTIONS as BUILTIN_FNS;
const BUILTIN_TYPES: [&str; 12] = ["int", "float", "decimal", "bool", "str", "i8", "i16", "i32", "byte", "u16", "u32", "u64"];

impl<'a> Checker<'a> {
    /// `main` takes nothing and gives nothing; both checkers say so alike.
    pub(crate) fn check_main_signature(&mut self, i: usize, span: Span) {
        let sig = &self.sigs[i];
        if !sig.params.is_empty() {
            self.err(span, "`main` takes no parameters", "read command-line arguments with `import std.process`, then `args = process.args()?` in `fn main() fails process.ArgError`");
        } else if sig.ret != Ty::Unit {
            let help = if sig.errs.is_some() { "`main` can fail but has no value: `fn main() fails E`" } else { "remove `-> …` from `fn main()`" };
            self.err(span, "`main` must not return a value", help);
        }
    }

    /// A program without `main` has no line to point at: the report is at
    /// the start of the entry file.
    pub(crate) fn no_main(&mut self) {
        self.err(Span::new(0, 0), "this program has no `fn main()`", "add `fn main() { … }`: it's where the program starts");
    }
}

impl<'a> Checker<'a> {
    /// Reports an error once: code the parser repeats, like a pure side
    /// of an `assert` shown in its report, is checked once per copy.
    fn err(&mut self, span: Span, msg: impl Into<String>, help: impl Into<String>) {
        let d = Diagnostic::new(span, msg).help(help);
        let module = self.current_module;
        let seen = self.diags.iter().zip(&self.diagnostic_files)
            .any(|(o, &m)| m == module && o.span == d.span && o.message == d.message);
        if !seen {
            self.diags.push(d);
            self.diagnostic_files.push(module);
        }
    }

    fn line(&self, span: Span) -> usize {
        self.files[self.current_module].line_of(span.start)
    }

    // ------------------------------------------------------------ declarations

    fn collect(&mut self, prog: &ast::Program) {
        for (i, f) in prog.fns.iter().enumerate() {
            self.collect_signature(f);
            match self.fn_index.get(&f.name) {
                Some(&first) => self.overloads.entry(first).or_insert_with(|| vec![first]).push(i),
                None => {
                    self.fn_index.insert(f.name.clone(), i);
                }
            }
            let mut seen = Vec::new();
            for p in &f.params {
                if seen.contains(&p.name) {
                    self.err(p.span, format!("parameter `{}` appears twice", p.name), "");
                }
                seen.push(p.name.clone());
            }
        }
        let groups: Vec<Vec<usize>> = self.overloads.values().cloned().collect();
        for group in groups {
            let spans: Vec<(usize, Span)> = group.iter().map(|&i| (0, prog.fns[i].name_span)).collect();
            self.check_overloads(&group, &prog.fns[group[0]].name, &spans);
        }
    }

    /// Append a signature using the active type scope. Name registration is
    /// separate so module-local names need not be globally unique.
    fn collect_signature(&mut self, f: &ast::FnDecl) {
        if BUILTIN_FNS.contains(&f.name.as_str()) {
            // A program that redefined `print` would read differently from
            // every other (ADR 0041).
            self.err(f.name_span, format!("`{}` is a builtin, so it can't be redefined", f.name), format!("give yours another name, like `my_{}`", f.name));
        }
        let generics = self.type_param_list(&f.generics);
        self.type_params = generics.clone();
        let params: Vec<(String, Ty)> = f.params.iter().map(|p| (p.name.clone(), self.resolve_value_type(&p.ty))).collect();
        let ret = f.ret.as_ref().map(|t| self.resolve_value_type(t)).unwrap_or(Ty::Unit);
        let (errs, infer) = match &f.fails {
            None => (None, false),
            Some(fails) => (Some(self.error_set(fails, &ret)), fails.errs.is_empty()),
        };
        self.type_params.clear();
        for (p, decl) in generics.iter().zip(&f.generics) {
            let errs_of = |t: &Ty| in_errors(t, p.index);
            if (p.bounds != 0 || !p.ifaces.is_empty()) && (params.iter().any(|(_, t)| errs_of(t)) || errs.iter().flatten().any(errs_of)) {
                self.err(decl.span, format!("`{}` stands for errors, so it can't have constraints", p.name), format!("write `{}` alone", p.name));
            }
            // One used by neither the parameters nor the result is given
            // where the function is called, `f[int](…)` (ADR 0058).
        }
        if let Some(at) = f.params.iter().find_map(|p| p.mutable).filter(|_| f.asynchronous) {
            self.err(at, format!("`{}` may suspend, so it can't take a `mut` parameter yet", f.name),
                "remove `mut` and return the changed value, or make the function synchronous");
        }
        let muts = f.params.iter().map(|p| p.mutable.is_some()).collect();
        self.sigs.push(Sig { params, ret, errs, infer, generics, muts });
    }

    /// The types after `!`: records or sum types, none of them the ok type.
    fn error_set(&mut self, fails: &ast::Fails, ok: &Ty) -> Vec<Ty> {
        let mut set: Vec<Ty> = Vec::new();
        for t in &fails.errs {
            let ty = self.resolve_type(t);
            match &ty {
                Ty::Error => {}
                Ty::Record(_) | Ty::Sum(_) if ty == *ok => {
                    self.err(t.span(), format!("{} is the ok value, so it can't also be an error", ty.name()), "declare a separate type for the error");
                }
                Ty::Record(_) | Ty::Sum(_) if set.contains(&ty) => {
                    self.err(t.span(), format!("{} is listed twice", ty.name()), "remove one");
                }
                Ty::Record(_) | Ty::Sum(_) => set.push(ty),
                // A type parameter stands for a set of errors (ADR 0058).
                Ty::Param(_) if set.contains(&ty) => self.err(t.span(), format!("{} is listed twice", ty.name()), "remove one"),
                Ty::Param(_) => set.push(ty),
                other => {
                    let help = "errors carry what went wrong: a record like `type ParseError(line: int)`, or a sum type like `type IoError = NotFound | Denied`";
                    self.err(t.span(), format!("an error must be a record or sum type, not {}", other.name()), help);
                }
            }
        }
        generic::canonical_errors(&mut set);
        set
    }

    /// A parameter's type, which can be a function's: `fn(int) -> int`.
    fn resolve_type(&mut self, t: &TypeExpr) -> Ty {
        let ty = self.resolve_type_parts(t);
        let what = match t {
            TypeExpr::Array(..) => "an array",
            TypeExpr::Map(..) => "a map",
            TypeExpr::Opt(..) => "an optional",
            TypeExpr::Tuple(..) => "a tuple",
            TypeExpr::Fn(..) => "a function type",
            _ => "a type argument",
        };
        if self.refuse_held_block(&ty, t.span(), what) {
            return Ty::Error;
        }
        ty
    }

    fn resolve_type_parts(&mut self, t: &TypeExpr) -> Ty {
        match t {
            TypeExpr::Fn(params, ret, errs, span) => {
                let ps = params.iter().map(|p| self.resolve_type(p)).collect();
                let r = ret.as_ref().map(|r| self.resolve_type(r)).unwrap_or(Ty::Unit);
                if errs.is_empty() {
                    return Ty::Fn(ps, Box::new(r));
                }
                let errs = self.error_set(&ast::Fails { errs: errs.clone(), span: *span }, &r);
                Ty::Fn(ps, Box::new(Ty::Fail(Box::new(r), errs)))
            }
            TypeExpr::Array(inner, _) => Ty::Array(Box::new(self.resolve_type(inner))),
            TypeExpr::Map(k, v, _) => {
                let key = self.resolve_type(k);
                let value = self.resolve_type(v);
                self.map_key(&key, k.span());
                Ty::Map(Box::new(key), Box::new(value))
            }
            TypeExpr::Tuple(items, _) => Ty::Tuple(items.iter().map(|t| self.resolve_type(t)).collect()),
            TypeExpr::Opt(inner, span) => match self.resolve_type(inner) {
                Ty::Opt(_) => {
                    self.err(*span, "an optional can't be optional", "`T?` already has `none`; use a sum type to tell two kinds of absence apart");
                    Ty::Error
                }
                t => Ty::Opt(Box::new(t)),
            },
            TypeExpr::Applied(name, args, span) if name == "decimal" => self.decimal_type(args, *span),
            TypeExpr::Applied(name, args, span) => self.applied_type(name, args, *span),
            TypeExpr::Size(n, span) => {
                self.err(*span, format!("`{n}` isn't a type"), "only `decimal[18, 2]` is written with numbers");
                Ty::Error
            }
            TypeExpr::Union(members, span) => {
                let set = self.error_set(&ast::Fails { errs: members.clone(), span: *span }, &Ty::Unit);
                if set.len() < members.len() {
                    return Ty::Error;
                }
                generic::error_set(set)
            }
            TypeExpr::Name(name, span) if name.contains('.') => match self.type_id_of(name) {
                Some(id) => self.bare_user_ty(id, *span),
                None => {
                    self.qualified_type_error(name, *span);
                    Ty::Error
                }
            },
            TypeExpr::Name(name, span) => match name.as_str() {
                other if self.type_params.iter().any(|p| p.name == other) =>
                    Ty::Param(self.type_params.iter().find(|p| p.name == other).cloned().expect("found")),
                "int" => Ty::Int,
                "float" => Ty::Float,
                "decimal" => {
                    self.err(*span, "`decimal` takes its digits and its scale, two numbers", "like `decimal[18, 2]`: 18 digits, 2 of them after the point");
                    Ty::Error
                }
                "bool" => Ty::Bool,
                "str" => Ty::Str,
                other if Fixed::ALL.iter().any(|f| f.name() == other) => Ty::Fixed(*Fixed::ALL.iter().find(|f| f.name() == other).unwrap()),
                other if self.type_ids.contains_key(other) => self.bare_user_ty(self.type_ids[other], *span),
                other if self.handle_id(other).is_some() => self.handle_ty(self.handle_id(other).unwrap_or_default()),
                other => {
                    let help = match other {
                        "string" | "String" => "the string type is `str`".to_string(),
                        "number" => "fastc has `int` and `float`".to_string(),
                        "integer" | "i64" | "isize" | "long" => "`int` is the 64-bit integer".to_string(),
                        "u8" | "uint8_t" | "char" => "the unsigned 8-bit integer is `byte`".to_string(),
                        "usize" => "sizes and indexes are `int`".to_string(),
                        "double" | "f64" | "f32" => "use `float`".to_string(),
                        "boolean" | "Bool" => "use `bool`".to_string(),
                        "void" | "None" | "unit" | "Unit" | "()" => "leave out `-> …` for a function that returns nothing".to_string(),
                        "Array" | "Vec" | "list" | "List" => "arrays are written `[T]`, like `[int]`".to_string(),
                        _ if self.ctors.contains_key(other) => {
                            let (id, _) = self.ctors[other];
                            format!("`{other}` is a variant of `{}`; use that type", self.type_names[id])
                        }
                        _ => near_match(other, BUILTIN_TYPES.iter().copied().chain(self.type_names.iter().map(|s| s.as_str())))
                            .map(|m| format!("did you mean `{m}`?"))
                            .unwrap_or_default(),
                    };
                    self.err(*span, format!("unknown type `{other}`"), help);
                    Ty::Error
                }
            },
        }
    }

    // ------------------------------------------------------------ functions

    /// Every body, checked. A function declared `-> T fails` fails with
    /// whatever its body passes up. Checking a body can grow its set,
    /// which callers then pass up too, so all bodies are checked again
    /// until no set grows; only the last round's diagnostics count. Sets
    /// only grow and are bounded by the types, so this ends.
    fn bodies(&mut self, prog: &ast::Program) -> Vec<HFn> {
        let baseline = self.diags.len();
        loop {
            let _round = profile::phase("check.bodies");
            types::sizes_reset();
            self.grew = false;
            self.diags.truncate(baseline);
            self.diagnostic_files.truncate(baseline);
            let mut fns = Vec::new();
            for (i, f) in prog.fns.iter().enumerate() {
                if self.fn_index.get(&f.name) == Some(&i) || self.overload_ok(i) {
                    fns.push(self.function(f, i));
                } else {
                    // duplicate: already reported; keep indices aligned
                    fns.push(HFn { site: None, name: f.name.clone(), instance: 0, params: vec![], ret: Ty::Unit, errs: None, locals: vec![], body: HBlock::default(), line: 0 });
                }
            }
            if !self.grew {
                self.refuse_stopped();
                return fns;
            }
        }
    }

    fn function(&mut self, f: &ast::FnDecl, index: usize) -> HFn {
        self.type_params = self.sigs[index].generics.clone();
        let hfn = self.function_body(f, index);
        self.type_params.clear();
        hfn
    }

    /// `[T, U: Ordered]` as type parameters, the constraints checked.
    fn type_param_list(&mut self, params: &[ast::TypeParam]) -> Vec<TyParam> {
        params.iter().enumerate().map(|(index, p)| {
            let mut bounds = 0;
            let mut ifaces: Vec<usize> = Vec::new();
            for (name, span) in &p.bounds {
                // An operator's constraint is the compiler's own interface (ADR 0120).
                let op = crate::operator::Op::named(name).filter(|_| bound::named(name).is_none());
                if let Some(op) = op {
                    self.ifaces.entry(op.id()).or_insert_with(|| op.iface());
                }
                let iface = op.map(|o| o.id()).or_else(|| self.type_id_of(name).filter(|&id| self.type_iface.get(id).copied().unwrap_or(false)));
                match (bound::named(name), iface) {
                    (Some(b), _) => bounds |= b,
                    (None, Some(id)) => {
                        let clash = ifaces.iter().find_map(|&other| {
                            let theirs = self.ifaces.get(&other)?;
                            self.ifaces.get(&id)?.fns.iter().find(|f| theirs.fns.iter().any(|g| g.name == f.name)).map(|f| (f.name.clone(), theirs.name.clone()))
                        });
                        if let Some((f, other)) = clash {
                            self.err(*span, format!("`{name}` and `{other}` both have `{f}`, so `{}.{f}()` would be unclear", p.name), "constrain it by one of them");
                        }
                        ifaces.push(id);
                    }
                    (None, None) => self.err(*span, format!("unknown constraint `{name}`"), "the constraints are `Eq`, `Ordered`, `Hash`, `Show`, `Data`, the operators `Add`, `Sub`, `Mul`, `Div`, `Rem` and `Neg`, and the interfaces you declare"),
                }
            }
            // An order or a hash comes with equality.
            if bounds & (bound::ORDERED | bound::HASH) != 0 {
                bounds |= bound::EQ;
            }
            TyParam { index, name: p.name.clone(), bounds, ifaces }
        }).collect()
    }

    fn function_body(&mut self, f: &ast::FnDecl, index: usize) -> HFn {
        let ret = self.sigs[index].ret.clone();
        let fails = self.sigs[index].errs.is_some();
        let mut cx = FnCx { locals: Vec::new(), scopes: vec![Vec::new()], index, ret: ret.clone(), loops: 0, lambdas: Vec::new(), lambda_errs: Vec::new(), par_lambdas: Vec::new(), hoisted: Vec::new(), statement_at: None, transactions: Vec::new(), unrelated: Vec::new(), must_fail: None };
        let mut params = Vec::new();
        let mut borrowed = Vec::new();
        let mut by_ref = Vec::new();
        for (p, (_, ty)) in f.params.iter().zip(self.sigs[index].params.clone()) {
            if let Some(span) = p.borrow {
                if !ty.needs_drop() && !ty.mentions_type_param() && !matches!(ty, Ty::Block(_) | Ty::Error) {
                    self.err(span, format!("a value of type `{}` is copied, so there is nothing to borrow", ty.name()), "remove `borrow`");
                }
                borrowed.push((params.len(), FnSite { span, module: self.current_module }));
            }
            if let Some(span) = p.mutable {
                if matches!(ty, Ty::Block(_)) || block::holds_block(&ty) {
                    self.err(span, format!("a `{}` can't be a `mut` parameter yet: it is used up exactly once", ty.name()),
                        "take the block and return it: `fn f(b: Block[T]) -> Block[T]`");
                }
                by_ref.push(params.len());
            }
            let id = self.declare(&mut cx, &p.name, p.span, ty, LocalKind::Param, p.mutable.is_some());
            params.push(id);
        }
        let body = match &f.body {
            // Each copy's body is written by the compiler (derive.rs); a
            // copy it doesn't write is never called.
            FnBody::Builtin(span) => {
                let line = self.line(*span);
                let why = HExpr { kind: HExprKind::Str(format!("`{}` is written by the compiler", f.name).into()), ty: Ty::Str };
                let stop = HExpr { kind: HExprKind::Builtin(Builtin::Panic, vec![why]), ty: Ty::Unit };
                HBlock { stmts: vec![HStmt { kind: HStmtKind::Expr(stop), line }], end_line: line }
            }
            // The last line's value is returned, as if by `return`.
            FnBody::Expr(e) => {
                let line = self.line(e.span);
                let kind = self.returned(&mut cx, e, true);
                HBlock { stmts: vec![HStmt { kind, line }], end_line: line }
            }
            FnBody::Block(b) => {
                let n = b.stmts.len();
                let mut stmts = Vec::new();
                let mut ended = false;
                for (i, s) in b.stmts.iter().enumerate() {
                    // A last line that returns on every path (a `match` whose
                    // arms all `return`) is a statement, not the value.
                    if i + 1 == n && (ret != Ty::Unit || fails) && !block_returns(std::slice::from_ref(s)) {
                        if let StmtKind::Expr(e) = &s.kind {
                            let line = self.line(s.span);
                            let kind = self.returned(&mut cx, e, true);
                            ended = matches!(kind, HStmtKind::Return(_) | HStmtKind::Raise(_));
                            stmts.push(HStmt { kind, line });
                            continue;
                        }
                    }
                    if let Some(st) = self.stmt(&mut cx, s) {
                        stmts.push(st);
                    }
                }
                if ret != Ty::Unit && !ended && !ret.has_error() && !block_returns(&b.stmts) {
                    let end = Span::new(b.span.end as usize - 1, b.span.end as usize);
                    self.err(
                        end,
                        format!("`{}` must end with a value of type {}", f.name, ret.name()),
                        format!("make the last line an expression of type {}, or `return` one", ret.name()),
                    );
                }
                HBlock { stmts, end_line: self.line(Span::new(b.span.end as usize - 1, b.span.end as usize)) }
            }
        };
        self.pop_scope(&mut cx);
        let module = self.current_module;
        let mut locals: Vec<Local> = cx.locals.into_iter().map(|l| {
            let site = matches!(l.ty, Ty::Block(_)).then_some(FnSite { span: l.span, module });
            Local { name: l.name, ty: l.ty, kind: l.kind, mutable: l.mutable, borrow: None, by_ref: false, site }
        }).collect();
        for (nth, site) in borrowed {
            locals[params[nth]].borrow = Some(site);
        }
        for nth in by_ref {
            locals[params[nth]].by_ref = true;
        }
        let errs = self.sigs[index].errs.clone();
        let mut hfn = HFn { site: None, name: f.name.clone(), instance: 0, params, ret, errs, locals, body, line: self.line(f.span) };
        if linear::mentions_blocks(&hfn) {
            hfn.site = Some(FnSite { span: f.name_span, module });
        }
        hfn
    }

    fn declare(&mut self, cx: &mut FnCx, name: &str, span: Span, ty: Ty, kind: LocalKind, mutable: bool) -> LocalId {
        if mutable && self.known_type(builtins::KnownType::Route).is_some() && !self.declares(builtins::KnownType::Route) && self.is_table(&ty) {
            self.err(span, format!("`{name}` is a route table that can change, so its routes can't be checked when compiled"),
                "build it from `get(…)`, `[…]`, `.mount`, `.through` and `.flatten()` (ADR 0057)");
        }
        // A constant's name stays the constant's (ADR 0116).
        if name != "it" && self.const_index.contains_key(name) {
            self.err(span, format!("`{name}` is a constant, so a local or parameter can't take its name"), "choose another name");
        }
        let id = cx.locals.len();
        cx.locals.push(LocalInfo { name: name.to_string(), ty, kind, mutable, used: false, span, field: None });
        cx.scopes.last_mut().unwrap().push(id);
        id
    }

    fn lookup(&self, cx: &FnCx, name: &str) -> Option<LocalId> {
        cx.scopes.iter().rev().flat_map(|s| s.iter().rev()).copied().find(|&id| cx.locals[id].name == name)
    }

    fn pop_scope(&mut self, cx: &mut FnCx) {
        let scope = cx.scopes.pop().unwrap_or_default();
        for id in scope {
            let l = &cx.locals[id];
            if !l.used && !l.name.starts_with('_') && l.kind != LocalKind::Param {
                let (span, name) = (l.span, l.name.clone());
                let help = if let Some(field) = &l.field {
                    format!("leave `{field}` out of the pattern: fields left out aren't checked")
                } else if l.kind == LocalKind::Pattern {
                    "write `_` in its place".to_string()
                } else {
                    format!("remove it, or rename it to `_{name}` to keep it")
                };
                self.err(span, format!("`{name}` is never used"), help);
            }
        }
    }
}

#[test]
fn source_sync_contract_accepts_direct_and_blocking_functions() {
    let src = "sync fn square(x: int) -> int = x * x\nsync fn output() { print(square(8)) }\nfn main() { output() }\n";
    let (ast, errors) = fastc_syntax::parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(ast.fns[0].synchronous && ast.fns[1].synchronous);
    assert!(!ast.fns[2].synchronous);
    let file = SourceFile::new("sync.fc", src.to_owned());
    assert!(check(&ast, &file).is_ok());
}

/// Whether `t` mentions type parameter `index`.
/// Whether type parameter `index` stands for errors in `t`: listed in a
/// `fails`.
fn in_errors(t: &Ty, index: usize) -> bool {
    match t {
        Ty::Param(_) => false,
        Ty::Array(x) | Ty::Opt(x) => in_errors(x, index),
        Ty::Map(k, v) => in_errors(k, index) || in_errors(v, index),
        Ty::Tuple(ts) => ts.iter().any(|t| in_errors(t, index)),
        Ty::Errs(ts) => ts.iter().any(|t| matches!(t, Ty::Param(p) if p.index == index)),
        Ty::Fn(ps, r) => ps.iter().any(|t| in_errors(t, index)) || in_errors(r, index),
        Ty::Fail(ok, es) => in_errors(ok, index) || es.iter().any(|t| matches!(t, Ty::Param(p) if p.index == index)),
        Ty::Record(r) | Ty::Sum(r) => r.args.iter().any(|t| in_errors(t, index)),
        _ => false,
    }
}

