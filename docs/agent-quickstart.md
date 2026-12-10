# Fastc agent quick reference (v1)

Use the installed compiler as the authority. Do not assume Rust, Go or Python syntax.
Start with a standalone .fc file. No network or package installation is needed for these examples.

## Workflow
1. Write source.
2. Run fastc check app.fc --json-v1.
3. Fix diagnostics, repeat until status is ok.
4. Run fastc fmt app.fc.
5. Run fastc run app.fc and verify expected output.
6. Use fastc build app.fc -o app for a native executable.
Debug execution: fastc run --debug app.fc (option before filename).
Read-only formatting: fastc fmt app.fc --stdout.
Check JSON v1: exit 0 ok, 1 source_error, 2 invocation_error, 3 io_error.
Never interpret a failed check as permission to remove validation or change requirements.

## Syntax examples
Bindings are inferred; use mut for reassignment. Comments start with #.
Functions use fn, types use type, blocks use braces.
Strings use double quotes. Arrays use [T], maps use {K: V}.
Use named or positional record constructors. Do not mix them.
Use catch for fallback from failed lookup.
Use it or explicit lambda parameters in collection pipelines.

### Records, maps and loops
```fastc
type Expense(category: str, amount: int)

fn main() {
    expenses = [Expense("food", 25), Expense("travel", 40), Expense("food", 15)]
    mut totals: {str: int} = {}
    for expense in expenses {
        totals[expense.category] = (totals.get(expense.category) catch 0) + expense.amount
    }
    for (category, amount) in totals.pairs().sort_by(p => p.0) {
        print(category, amount)
    }
}
```
Expected output:
food 40
travel 40

### Collection pipeline
```fastc
fn main() {
    values = [1, 2, 3, 4, 5]
    result = values.filter(it > 2).map(it * 2).reduce(0, (acc, x) => acc + x)
    print(result)
}
```
Expected output: 24

## Boundaries
Local module commands are experimental. Inspect repository examples before using imports.
Do not assume package registry, HTTP, async/await, or stable concurrency APIs exist.
Use fastc --help for actual command signatures.
Generated programs can have side effects; inspect source before running.

## Offline examples
Run `fastc examples` to list names. Run `fastc examples expense-report` to print source, or redirect it into a new file and check it. Examples are embedded from the repository at build time.

## Semantic inspection (experimental)
Use `fastc symbols app.fc --json` for checked declarations, or append `--locals` for inferred local types, mutability and binding kinds. Standalone valid files only. Local IDs are function-local HIR indices, not stable across edits; the output is not a lexical scope map and may include compiler-generated bindings. On failure use `fastc check app.fc --json-v1` for structured diagnostics.

Symbol responses now include a status and, for checked source, a revision of the exact UTF-8 bytes read. The revision uses FNV-1a 64 plus byte length, a non-cryptographic change detector only. Never use it as proof of identity or permission to apply edits. Source errors include structured diagnostics; invocation and I/O failures include error_code. Exit codes match check JSON v1.

## Built-in API discovery (experimental)
Use `fastc docs map --json` for method names and `fastc docs map --json --signatures` for concrete signatures on a `{str: int}` map. The latter derives types from the checker's shared map signature resolver and has checker regression fixtures. Other receivers have partial signature coverage.

Non-map receivers also accept `--signatures`. Numeric operations report `zero_argument_builtin_subset`; arrays report `simple_mutation_and_higher_order_subset`, strings report `simple_text_and_mutation_subset`, and string arrays report `simple_text_mutation_and_higher_order_subset`. Push/pop signatures require mutable bindings. Higher-order array signatures use symbolic inferred types U, A and K; K must be orderable. Typed UTF-8 decoding and take remain outside signature coverage. Missing entries do not imply unsupported methods; use the method-name query for broader discovery.

Text signature parameter names describe their roles (for example `needle`, `start`, `old`, `new`, `separator`); these are documentation labels, not named-call syntax.
