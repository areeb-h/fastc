# ADR 0065: Stability and compatibility contract

- **Status:** Accepted 2026-12-13, as directed in review: three levels,
  Experimental, Preview and Stable, a single source for each feature's
  level, and the twelve contradictions between documents resolved
  before anything is promoted.
- **Date:** 2026-12-13
- **Builds on:** the [constitution](../language/constitution.md)
  (Admission), the [language change contract](../language-change-contract.md),
  the [engineering assurance policy](../engineering-assurance.md), the
  [feature matrix](../feature-matrix.md), ADR 0001 (decision records),
  ADR 0043 (std modules) and `docs/capabilities-v1.json`.

## Context

Every language feature and std module added since 2026-12-12 is
labelled experimental, and a handful of older ones are labelled
supported. What either label promises was never written down, and an
audit on 2026-12-13 found:

- Three vocabularies for status that don't map onto each other: the
  constitution's proposed, specified, implemented, validated and stable;
  `capabilities-v1.json`'s `supported`, `experimental`, `in_progress`
  and `not_available`; and the feature matrix's evidence labels D, O
  and R.
- No procedure for promoting a language feature. The stabilization
  milestone covers optimization switches only.
- No compatibility window: there has been no release, so "a deprecation
  lasts a full release" (ADR 0043) has no length.
- Twelve places where documents disagree about a feature's status
  (section 6).

## Decision

### 1. Three levels

| | Experimental | Preview | Stable |
|---|---|---|---|
| Meaning | Implemented and tested; the design may still change | Validated: its semantics are settled and checked | Supported across releases |
| May change | In any commit, with its ADR's "as implemented" record updated | Only through an ADR revision, with migration notes in `CHANGELOG.md` | Only through an ADR, with a deprecation period (section 4) |
| May be removed | Yes, by an ADR saying so | Yes, by an ADR, with migration notes | Only after deprecation |
| Labelled in docs and help | "(experimental)" | Nothing, or "(preview)" where both appear | Nothing |

What each level requires is cumulative:

- **Experimental:** an accepted ADR; positive and negative tests; the
  feature in `capabilities-v1.json` and the feature matrix; docs labelled.
  Each feature's ADR names what would graduate it, or retire it.
- **Preview:** everything for Experimental, and:
  - the ADR's exit checks met, or each unmet one replaced by an ADR
    revision saying why;
  - semantics written in the language spec or the ADR, with evaluation
    order, failure behaviour and resource effects;
  - positive, negative and boundary fixtures, named by path in the
    feature matrix, and a formatter test for syntax;
  - a full gate (`scripts/gate.sh`) from a clean checkout of a revision
    at or after the feature's last change, recorded in `docs/roadmap.md`
    with the revision, compilers, target and results;
  - no document contradicting its level (the hygiene check, section 5).
- **Stable:** everything for Preview, and:
  - a release: a tagged version with its `CHANGELOG.md` section;
  - qualification on Linux x86_64 with GCC and Clang, and, for anything
    with C in std or the runtime, on one more target (Linux aarch64 or
    macOS);
  - performance or memory claims backed by recorded, matched
    measurements on a machine named in the record. A noisy or
    inconclusive measurement supports no claim.

Nothing is Stable today: there has been no release and no second
target. A statistical gate stage whose verdict is inconclusive is not a
failure and is not evidence.

### 2. One vocabulary

| Constitution | `capabilities-v1.json` | Level |
|---|---|---|
| proposed, specified | `not_available` (or absent) | none: not shipped |
| implemented, partly | `in_progress` | none: not shipped as a whole |
| implemented | `experimental` | Experimental |
| validated | `supported` | Preview |
| stable | `stable` | Stable |

`capabilities-v1.json` keeps its values, so tools reading version 1 see
no change; `stable` is added, unused until the first release. The
feature matrix's D, O and R stay what they are: labels for the kind of
evidence a row has, not its level.

### 3. One source

`docs/capabilities-v1.json` is the authority for the level of every
command, language feature, std module and format. `docs/stability.md`
lists them for people, with each level and what blocks the next one.
Every other document defers to these two: README, the language spec, the
feature matrix, roadmaps, ADR statuses, `fastc --help`, `fastc agent`
and the editor extension. A change of level edits
`capabilities-v1.json` first, in the same batch as every document that
mentions it (the language change contract).

### 4. Compatibility

- **Language and std:** a Stable feature is never removed or changed in
  meaning without an ADR. Deprecation gives a warning with the
  replacement for at least one release and at least 90 days, whichever
  is longer, before removal.
- **Machine-readable formats** (`fastc.log/1`, `fastc.log-catalog/1`,
  `fastc.capabilities.v1`, JSON diagnostics and the rest): a version
  never changes incompatibly. Adding a key is compatible; removing or
  retyping one, or changing what a value means, is a new version. Each
  JSON output names its format: results of `check --json-v1` (module
  programs included), `check-buffer` and `test --json` with
  `"schema_version":1` (`capabilities-v1.json`'s `diagnostics.format`,
  `json-v1`), and documents with a `"schema"` or `"format"` string, like
  `fastc.capabilities.v1` and `fastc.log-catalog/1`.
- **Generated C and the runtime's ABI:** not covered at any level. The
  generated C is an implementation detail; ADR 0042's interop surface is
  the only C boundary with a contract.
- **Before the first release** Preview is the highest level, and
  `CHANGELOG.md`'s "Unreleased" section carries migration notes.

### 5. Promotion and the check that keeps documents agreeing

Promoting a feature is one batch: the evidence of section 1 recorded,
then `capabilities-v1.json`, `docs/stability.md`, the feature matrix row
and every document mentioning the feature changed together. Demoting
follows the same path.

`scripts/check-status.py`, run by the gate's hygiene stage, fails when:

- `capabilities-v1.json` uses a value outside section 2's table;
- `docs/stability.md` and `capabilities-v1.json` disagree about any
  entry, or one lists an entry the other doesn't;
- a command `fastc --help` shows disagrees with its level: an
  experimental command without "(experimental)", or a non-experimental
  one with it; or a command in help is missing from
  `capabilities-v1.json`.

### 6. The contradictions, resolved in this batch

As found by the audit and rechecked against this revision; each is
fixed here, and section "As implemented" records how.

1. `array_slices` was `supported` with no matrix row or validation
   record; string views were in neither inventory.
2. `positional_records` was `supported` while the matrix and spec say
   its rejection audit is pending.
3. `local_modules` was `supported` while the spec says modules need a
   contract audit before certification.
4. `fastc --help` and `capabilities-v1.json` disagreed about which
   commands exist and which are experimental.
5. The roadmap said `bench/http` measures route tables; its results
   predate them, and its app doesn't use them.
6. Three documents disagreed about whether full certification happened.
7. The three status vocabularies (section 2).
8. The feature matrix and `capabilities-v1.json` covered different
   features.
9. `fastc test --json` named its format `schema_version` while other
   outputs use `schema`: in fact four commands share `schema_version`,
   the `json-v1` result format, and no document said so.
10. ADR 0055's exit check "`todo_server.fc` uses all five" isn't met,
    and its status doesn't say so; ADR 0054's doesn't mention ADR
    0008's missing benchmark.
11. Planned changes to implemented features weren't cross-referenced.
12. No document defined how a language feature is promoted.

## Consequences

- `positional_records`, `local_modules` and `array_slices` go back to
  experimental until their audits are done: this ADR demotes what the
  evidence doesn't support rather than promoting anything.
- Every later ADR names its graduation path, and every promotion is an
  auditable batch.
- The first release is what makes Stable possible; until then the
  strongest promise is Preview.

## As implemented

Implemented 2026-12-13. Each contradiction of section 6:

1. `array_slices` is experimental; `string_views` is a new experimental
   key; both have feature matrix rows, and ADRs 0049 and 0050 say so.
2. `positional_records` is experimental until the rejection audit the
   matrix names.
3. `local_modules` is experimental until the module contract audit;
   ADR 0041 records the move back. (The audit is ADR 0113;
   `local_modules` is Preview since ADR 0070 batch 4, 2026-12-18.)
4. `capabilities-v1.json` lists every command help shows (24), with
   `check`, `fmt` and `run` arguments as help gives them; help labels
   every experimental command. The status check enforces both.
5. The roadmap says what `bench/http` measured, when, at which revision,
   and that ADR 0057's comparison is not done.
6. `stabilization-validation.md` and `engineering-assurance.md` mark
   their entries historical and point to the roadmap's gate records,
   which now include `ba1d3e3`'s full gate (15/15, the working checkout,
   so not a clean-checkout certification).
7. Section 2's table; `capabilities-v1.json` gains `status_levels`,
   describing each value, and the constitution and language spec point
   here.
8. The matrix gains rows for slices, string views, local modules,
   function values, failing function values, ADR 0055's features, tests,
   packages, std.sqlite, std.net and std.http's server. Sparse fieldsets,
   typed bodies and `writable:` stay within `views` and `field_rules`.
9. Not a contradiction as found: `check --json-v1`, `check-buffer` and
   `test --json` all use `"schema_version":1`, the `json-v1` format;
   section 4 now names both conventions. (Corrected by ADR 0070: this
   item and section 4 also named `check-modules`, which prints
   diagnostics as text and has no JSON output.)
10. ADR 0055 and ADR 0054 state their unmet exit checks, and
    `stability.md` names them as what blocks Preview.
11. ADR 0051 and `stability.md` point to ADR 0053's change to
    `fastc.lock`; ADRs 0062 and 0063 had no stale text.
12. Section 5 is the procedure; `stabilization-milestone.md` states that
    it covers optimization switches only, and the language change
    contract points here.

`scripts/check-status.py` runs in the gate's hygiene stage. It was
checked to fail on a level changed in `stability.md` and on a missing
row. Nothing was promoted.
