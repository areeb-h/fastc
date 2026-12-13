# Language change completion contract

Every addition, modification, deprecation or removal of a language feature,
standard API, diagnostic contract or public CLI behavior must include its
affected developer tooling, examples and agent-facing interfaces in the same
change batch. This is a definition of done, not a later cleanup milestone.

- Update the language reference, relevant ADR and roadmap status.
- Update VS Code grammar, highlighting, snippets, formatting, diagnostics,
  completion and navigation where affected; keep future language-server
  integrations consistent. Do not advertise tooling that does not exist.
- Update representative examples, expected output and regression fixtures.
  Check and execute affected runnable examples; verify formatting idempotence.
- Update offline agent reference (`fastc agent`), capability manifest,
  embedded examples, API discovery (`fastc docs`), semantic inspection and
  structured diagnostics wherever affected. Prefer shared compiler metadata.
- Preserve machine-readable schemas and exit contracts; version incompatible
  changes and test both success and failure responses.
- Validate affected compiler, runtime, CLI and editor paths; record commands
  and actual outcomes. For unavailable validation, mark the change pending.
- Explicitly record any unaffected surface as not applicable with a reason.
  Do not invent support or silently defer affected tooling. Experimental work
  must remain labeled experimental across all surfaces.
- Keep each entry's level in `docs/capabilities-v1.json` and
  `docs/stability.md`; promote or demote only as ADR 0065 describes.
  `scripts/check-status.py` checks they agree with `fastc --help`.

A feature is not complete until these obligations are satisfied. Internal
refactors with no observable change may record why public surfaces are
unaffected. Never weaken existing tests to satisfy the contract.

## Repository-wide documentation integrity (mandatory)

For every change, audit all affected claims across the entire repository, not
only the files edited by the implementation. Search README files, language
references, guides, ADRs, roadmaps, research reports, benchmarks, examples,
code comments, editor documentation, CLI help, agent instructions and
machine-readable manifests. Correct contradictory, obsolete or misleading
claims in the same batch; remove obsolete guidance or clearly mark it superseded.

- Verify commands, syntax, API signatures, defaults, limitations and platform
  support against the current implementation and executable tests.
- Distinguish proposed, experimental, implemented, validated and released
  features. Never present plans as existing functionality.
- Preserve historical ADRs and benchmark evidence with explicit dates,
  revisions, configurations and supersession notices; do not rewrite history
  or present historical measurements as current results.
- Verify links, examples, expected output and cross-document consistency.
- Record the audit scope, checks performed, corrections and remaining blockers.
  A change cannot be marked complete while known stale claims remain.
- Prefer generated references and shared metadata; add automated drift checks
  and documentation tests as infrastructure permits. Manual review remains
  mandatory until automated coverage is sufficient.

A repository-wide audit is also required before release. Do not claim that all
documentation is current unless the audit and its validation support that claim.
