# ADR 0088: Schema contracts and rolling deployments

- **Status:** Accepted in direction 2026-12-14 (the owner's review),
  with *Revision 1*'s additions. Nothing is implemented.
- **Date:** 2026-12-14
- **Builds on:**
  - ADR 0083: the Native Data IR's `contract` field, `require_schema`
    and its fingerprints, and `schema_policy`;
  - ADR 0084: the PostgreSQL catalogue.

## Context

ADR 0083's `require_schema` with `schema_policy = "exact"` accepts only
the schema this exact program's migrations produce. That is safe, but a
rolling deployment runs old and new versions of a program against one
database at once:

1. the database is migrated forward;
2. old instances are replaced one by one.

Under `exact`, every old instance refuses the migrated schema.

What matters is not whether the migration numbers match. It is whether
the schema gives the program everything it relies on.

## Decision

### 1. The contract

When compiling, the checker writes each database's contract from the
program's statements (the IR's `contract` field), its `table` records and
its key operations. For each table the program uses:

- **The columns it reads,** with the types and nullability it decodes
  them as, at ADR 0083's levels. A column it decodes as non-optional
  must stay not-null. A column decoded with a narrower type, such as
  `u8`, records that range.
- **The columns it writes,** with the types it binds.
- **What its inserts need.** Every column an `INSERT` leaves out must
  have a default or be generated. Every not-null column must be given
  or defaulted.
- **Keys and constraints it relies on:**
  - the primary key of each `table` record;
  - unique constraints its `ON CONFLICT` targets name;
  - foreign keys only if the program's own logic is declared to rely on
    them, with `relies_on` in `fastc.toml`. They are not inferred.
- **Functions, types and enums its SQL calls or decodes,** with
  signatures (PostgreSQL).
- **The privileges each statement needs:** `SELECT`, `INSERT`,
  `UPDATE` or `DELETE` on each table, and `EXECUTE` on functions.

The contract is written to `fastc build --contract` output and embedded
in the program. `fastc db contract DATABASE` prints it.

### 2. Checking it

`db.require_schema()?` with `schema_policy = "compatible"`:

1. Reads the live schema: the same introspection as ADR 0083's
   fingerprint.
2. Checks every item of the contract against it. Each unmet item fails
   `SchemaIncompatible`, naming it, for example "`orders.total` is
   nullable, read as `decimal[20, 4]`", or "`users.verified` is
   `NOT NULL` without a default, and `insert` into `users` doesn't
   give it".
3. Checks the migration history:
   - every applied migration the program also has must have the same
     checksum;
   - migrations the program doesn't have are allowed (the database may
     be ahead);
   - **migrations the program has that aren't applied** are allowed only
     if the contract holds without them, and are reported.

`fastc db check-contract DATABASE --program OLD.contract` checks a
program's contract against the schema a new migration set produces,
without a database. CI runs it for the previous release's contract
before merging a migration, so "this migration breaks the running
version" is found before deploying.

### 3. What compatibility doesn't cover

The contract covers names, types, nullability, defaults, keys, called
signatures and privileges. It can't see meaning:

- a column whose values change meaning (cents to units);
- a trigger that changes what a write does;
- a check constraint that newly refuses values the old program writes.

Check constraints are listed in the report as **unverified** when they
are added after the program's migrations. The guide describes the
expand-then-contract pattern, which keeps both versions' contracts true:

1. add nullable or defaulted columns;
2. deploy;
3. backfill;
4. tighten;
5. remove old columns only after no running version reads them.

## Rejected alternatives

- **Version ranges** ("runs on schema 14 to 17"). They depend on
  someone writing the range correctly. The contract is derived from the
  code.
- **Exact only.** That forbids rolling deployments.
- **No check.** That finds a dropped column on the first request that
  reads it.

## Slices and acceptance criteria

| Slice | What | Acceptance |
| --- | --- | --- |
| SC1 | Contracts derived and embedded; `fastc db contract` | The books recipe's contract reviewed by hand |
| SC2 | `schema_policy = "compatible"` in `require_schema` | An added nullable column passes; a dropped read column, a tightened nullability or a new required column without a default fails, naming it |
| SC3 | `fastc db check-contract` against a migration set offline; privileges (PostgreSQL) | CI test: a migration breaking the previous release's contract is refused before merge |

## Revision 1 (2026-12-14, after the owner's review)

The contract adds, for PostgreSQL where the catalogue has them:

- **Views the program reads.** The view's columns are checked like a
  table's. The view's definition is fingerprinted, and a changed
  definition is reported as **unverified**, since its meaning may have
  changed while its columns didn't.
- **Row-level security.** Each table the program uses records whether
  RLS is enabled and the names of its policies. A policy added, removed
  or changed is reported as unverified, because what rows a program sees
  is a meaning change.
- **Collations** of compared, ordered or unique text columns. A changed
  collation changes ordering and uniqueness, so it is incompatible for
  columns the program orders by or relies on for uniqueness.
- **Extensions and their versions** for each extension whose functions
  or types the program uses. A different major version is unverified.
- **Constraint changes.**
  - A `CHECK` or foreign key added, removed or changed on a table the
    program writes is reported. It is unverified when added: it may
    refuse values the program writes.
  - A removed `UNIQUE` the program relies on for `ON CONFLICT` is
    incompatible.

Everything the contract can't classify is listed as unverified, never
passed silently. `schema_policy = "compatible"` fails on incompatible
items. On unverified items it warns, or fails with
`unverified = "refuse"`.

Each item is an acceptance test in SC2 and SC3.
