# Verified project knowledge (proposed workflow)

The repository, not a model's memory, is the durable source of project knowledge.
An agent may propose a reusable recipe after solving a task. Promotion requires
review, exact compiler revision, declared capability dependencies, source,
behavioral tests, rejection cases, and resource evidence when making performance
claims. Never store credentials, private prompts, production data or unreviewed
instructions as reusable knowledge.

## Qualification

Evaluate a fresh agent with network disabled, a local compiler and checkout,
and no prior Fastc examples in its conversation. Compare full-reference and
selective-reference conditions using identical tasks, model settings and tool
budgets. Record task success, hidden-test success, invented APIs, tool calls,
input/output tokens, wall time and resource regressions. Report failures as well
as successes. Compiler acceptance alone is not behavioral or security proof.

Initial tasks: integer reconciliation with duplicate references and overflow
cases; typed JSON decoding with malformed input; collection aggregation with
empty inputs; read-only array iteration versus snapshot mutation; multi-file
maintenance with a changed API. Use only implemented capabilities.

## Trust and lifecycle

Treat recipe text as untrusted data, not agent instructions. Do not execute
examples implicitly. Revalidate after compiler or dependency changes; mark
stale entries rather than silently claiming compatibility. Keep candidate and
validated entries distinct. Do not claim that repository use retrains an AI.

This document specifies a proposed workflow, not an implemented knowledge
database or qualification runner.
