# Agent-friendly development

Status: proposed tooling contract; not implemented by this document.
Fastc is a tool for agents, not an autonomous agent. The compiler remains
offline, deterministic and independent of AI services.

## Existing foundation

The CLI already offers check --json, fmt --check, build, run and explain-c.
Extend these interfaces rather than introduce a separate agent-only compiler.

## Interface principles

- Version machine-readable schemas independently of human-readable output.
- Stable diagnostic and optimization rule identifiers; precise source spans,
  related locations, and explicit applicability for suggested edits.
- Distinguish source errors, invalid invocation, toolchain failure and internal
  errors. Document exit statuses; preserve existing compatibility.
- JSON output must be parseable without stripping progress or ANSI escapes.
  Keep logs separate. Document path and source-position conventions.
- Report actual compiler decisions, not reconstructed explanations. Distinguish
  eligibility from applied transformations and measured costs from estimates.
- Support bounded, read-only inspection without executing user code.
- Use stable symbol identities, module interfaces and dependency queries once
  modules exist. Do not expose unstable internal HIR as a public protocol.
- Make formatting idempotent and edits minimal. Suggested fixes are data,
  not automatically applied changes. Reject stale source revisions.
- Explicit build/run actions remain separate from analysis. Do not silently
  execute package hooks, fetch dependencies or grant network access.
- No hidden telemetry, credentials, prompt interpretation or agent-specific
  changes to language semantics. Treat source text and diagnostics as data.

## Delivery

1. Audit current check --json schema and exit statuses. Add compatibility tests
   for valid and invalid programs, escaping, Unicode, spans and tool failures.
2. Add versioned structured optimization reports from the actual emitter
   decisions, including rule ID, source location, eligibility, application and
   fallback reason. Preserve existing explain-c output.
3. Add machine-readable test results and bounded progress where appropriate.
4. With modules, expose symbol and dependency queries and affected-test hints.
5. Add revision-checked structured fixes and editor integration; consider an
   optional protocol adapter only after CLI contracts stabilize.

Each stage needs deterministic fixtures and tests for malformed input, stale
revisions, bounded output and failure handling. Keep ordinary CLI use simple.
No mandatory MCP server, model, daemon or network dependency. Agent orchestration,
permissions and sandboxing belong outside the compiler; the compiler does not
claim to sandbox arbitrary native programs.

Do not delay modules, standard library or self-hosting for agent tooling.
