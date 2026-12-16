# Grouped imports — implementation plan (proposed)

Status: proposal, not shipped. Base: main 5f84f2c (v0.2.8). Follow AGENTS.md, docs/language-change-contract.md and docs/security-guidelines.md. Allocate an ADR number only after checking current main. Rebase or merge current main before implementation; do not overwrite parallel work.

## Goal and user-facing syntax

Keep explicit dependencies at the top of each file. One keyword, one compositional grammar, no runtime overhead. Preserve all existing valid imports and their resolution.

```fastc
import std.http
import std.json.{encode, decode}
import std.{http, json, time}
import {
    std.{
        http,
        json.{encode, decode},
        time.{now, sleep},
        postgres
    },
    app.{
        models.{User, Account},
        services.{transfer, balance},
        middleware.auth
    }
}
```

Examples are proposed syntax; verify actual exported names and package paths before using them as executable fixtures. Optional aliases such as `std.postgres as pg` and `json.{encode as serialize, decode}` are a subsequent slice, not a prerequisite for grouping. Do not invent app/pkg roots: audit current package path rules first; introduce root aliases only in a separate reviewed ADR if needed. No implicit imports, wildcards, directory-based module changes, new dependencies or runtime loading.

## Compatibility and resolution contract

Current Rust parser crates/syntax/src/parser/module.rs returns one ImportDecl; module_decl.rs distinguishes Module and Names. parser.rs pushes that declaration. Existing flat selective imports must keep their original meaning, even when a child module has the same name as an exported symbol. Do not blindly flatten every dotted leaf to a module import.

Audit loader, module path validation, export lookup, dependency lock verification, diagnostic spans, import cycles, test imports, generated imports and self-hosted equivalents before selecting representation. Preserve legacy interpretation whenever an existing declaration resolves successfully. For newly introduced group contexts, resolve a bare leaf against the exact permitted child module and exported symbol of its prefix; if both are valid, diagnose ambiguity and suggest an explicit standalone module path or selective import. Do not use filesystem search order, fallback on arbitrary loader errors, or bypass export/privacy rules. A missing module is distinct from a malformed, forbidden or failed-to-load module. In legacy flat syntax, only allow module grouping fallback when the prefix is a namespace rather than a resolvable module; if a real module exists and the requested export is missing, retain the old diagnostic. If this prevents a desired mixed form, propose an explicit disambiguator rather than silently changing behavior. Define and test the precise rule in the ADR before coding.

## Implementation slices

1. Inventory: locate all consumers of ImportDecl, parser dumps, formatter, LSP, module loader, self-hosted parser/loader/modules/symbols/checker, CLI and agent reference. Record baseline tests and current grammar. Establish fixtures for legacy imports and collisions.
2. Grammar: recursive import tree with dotted segments, brace groups, commas, optional trailing comma, newlines/comments and root-level group. Reject empty groups, missing separators, invalid segments and malformed aliases. Preserve source spans per leaf and statement. Bound nesting, total leaves and expanded path length (existing 4096-byte limit); choose documented bounds after auditing existing limits. Avoid exponential expansion and stack overflow. Keep existing flat syntax AST/output identical where possible; normalize only unambiguous leaves, defer resolution-dependent choices to loader. No partial declaration on parse error.
3. Resolver: reuse existing canonical ModulePath and package authorization. Resolve each unique module once, preserve import order and existing duplicate/conflict behavior. Reject ambiguous new leaves with precise spans and explicit alternatives. Test cyclic graphs, private exports, missing dependencies and lockfile enforcement. Do not broaden dependency permissions.
4. Tooling parity: update Rust and Fastc ports in same batch, including parser dumps, loader/module/symbol dumps and any affected checker. Formatter must be idempotent, preserve comments and never change import meaning; retain existing formatting for legacy files unless explicitly requested. LSP completion, hover, go-to-definition, diagnostics, rename and semantic highlighting must work for nested leaves. Audit VS Code grammar and agent-facing references.
5. Aliases (separate coherent slice): audit keyword and namespace collisions, module aliases and selective symbol aliases, duplicate bindings, shadowing, tooling and self-host parity. No alias on a group unless semantics explicitly specified. Do not claim aliases shipped until all surfaces pass.
6. Documentation: ADR, language reference, capabilities, agent guide, examples, changelog and repository-wide stale-claim audit. Keep proposed versus validated status explicit. Update roadmap; no release bump or website deployment without approval.

## Validation and merge gate

- Unit tests: legacy AST and diagnostics unchanged; nested and unified groups; multiline/comments/trailing commas; invalid grammar, bounds and error recovery; collision and missing/private symbol cases.
- Integration: compare equivalent old/new programs' checked symbols, diagnostics, dependency graph, generated C (normalize source-location metadata only where necessary), runtime output and executable footprint. Include local modules, std, locked external packages, test-only imports and generated imports.
- Security: path traversal and invalid paths refused, no implicit package fetch, no unauthorized module visibility, bounded malformed input. Follow private reporting rules for unfixed vulnerabilities.
- Run targeted syntax, loader, CLI, formatter and LSP tests using actual crate names discovered in Cargo.toml; run cargo fmt checks according to repository conventions. Run all nine self-host scripts listed in AGENTS.md and the repository release gate in shipped configuration. Include research controls where relevant. Record exact commands, exit status, counts, known baseline failures and environment; do not report unexecuted tests as passed.
- Measure compile time and memory on a representative large import graph; compare equivalent old/new source and ensure no unnecessary modules loaded or linked. Report measurements, not estimates.
- Keep commits small and coherent; do not merge main until compatibility, parity and security review pass. If a semantic ambiguity cannot be resolved compatibly, stop that slice and document the choice rather than changing existing behavior.

## Handoff

Implement on language/grouped-imports. Start with the inventory and ADR, then deliver working code and tests, not just a plan. Commit each validated slice. Report actual diffs, test evidence, unresolved issues and next steps. Main must remain untouched until review.
