# Fastc language contract — initial compatibility baseline

Status: provisional inventory, not a new semantic authority. Accepted ADRs govern conflicts; resolve discrepancies explicitly before changing implementation or tests. See principles.md and feature-matrix.md. The design.md document is a historical proposal, not proof of implementation.

## Core
Bindings are immutable by default; mut permits mutation. Unused bindings are rejected unless prefixed with _. Functions have block or expression bodies. Conditions require bool. Control flow includes if/else, conditional expressions, while, range and collection for loops, break and continue. Operators and/or/not are used instead of symbolic logical operators.

## Values and arithmetic
Documented types include int (64-bit), float, bool, str, arrays, tuples, records, sum types, optionals and maps. Fixed-width integers include i8, i16, i32, byte, u16, u32 and u64. Integer arithmetic checks overflow; explicit wrap conversions truncate bits. / returns float; // and % use Euclidean semantics. Shift amounts outside the width fail. Exact float exceptional-value and rounding contracts require ADR/API audit; do not infer them from C.

## Records and matching
Named construction and record spreading are documented. `User(id:, name:)` is shorthand for labeled local-name values; it uses existing field/type validation. Positional construction was observed working on the managed-frames branch and is covered by a new positive fixture; formal acceptance and argument rejection audit remain pending. Records have value semantics and fieldwise equality. Sum types support exhaustive match, variants, guards, literals and ranges. Unreachable arms are rejected. Experimental (ADR 0058): functions and types take type parameters in brackets, `fn first[T](xs: [T]) -> T?`, `type Page[T](items: [T])`, with the builtin constraints `Eq`, `Ordered`, `Hash`, `Show` and `Data` (converts to and from JSON, ADR 0056); type arguments are inferred from the arguments, or for one used only by the result from where the result goes, and each use is compiled as a copy. Interfaces (`interface Shape { fn area(self) -> float }`) are constraints satisfied by functions of their names, with no `impl`; functions in one module may share a name when their first parameters have different types. A type parameter in a `fails` clause stands for a set of errors (`fn retry[T, E](n: int, f: fn() -> T fails E) -> T fails E`), and `E | F` joins two. `std.http` routes (`get("/tasks/{id}", show)`, ADR 0057) are checked against their handlers when compiled, as are their tables (duplicates, `mut`), cookie attributes and CORS origins.

## Failure
T? represents optional values. `T fails E` describes typed errors; bare `fails` infers errors. A unit function uses `fn work() fails E`. `fail value` explicitly leaves with a declared or inferred error record, sum or caught error union. `?` propagates absence/errors and `catch` handles them. Legacy `!` contracts and implicit error returns remain transitional during SC1 migration. Runtime panic diagnostics include source locations. Preserve evaluation and failure ordering across optimization profiles.

## Collections and ownership
Arrays, strings, maps and records preserve documented value semantics through compiler-directed ownership and RC/COW. Maps preserve insertion order, equality ignores order, missing indexed keys panic, get/remove return optionals. Iteration and mutation contracts follow accepted ADRs. Lambdas are specialized; documented restrictions on storage and mutable captures remain until explicitly revised. UTF-8 byte slicing checks character boundaries; byte-to-string conversion validates input.

## Compatibility
No silent removal or semantic change. An intentional change needs an ADR, migration guidance, positive and negative regression coverage, and updated API documentation. Experimental capabilities are not stable promises. Concurrency, modules, interop, resource exhaustion, ABI and complete builtin signatures require dedicated contract audits before certification.
