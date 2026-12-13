# Offline application recipes

These new recipes are candidate examples awaiting compiler validation. They use
existing collection and record patterns from expense_report.fc. Run
`fastc check FILE --json-v1` before use and `fastc run FILE` only when execution
is authorized. No network or external packages are needed.

| Recipe | Source | Expected output rows (space-separated) |
|---|---|---|
| Reconciliation | examples/recipes/reconciliation.fc | B 100; C 500; D -300 |
| Risk rules | examples/recipes/risk_rules.fc | 1 approve; 2 review; 3 reject |
| Inventory aggregation | examples/recipes/inventory.fc | A 13; B 5 |

## Composition guidance

Reconciliation aggregates signed differences by reference, including missing
references on either side. Use integer minor units and separate currencies
before aggregation. This is not a production ledger: duplicate identifiers,
overflow, currency validation and durable audit need explicit policies.

Risk rules separate pure decisions from transport and persistence. The thresholds
are fictional examples, not lending policy. Add boundary tests before changing
rules.

Inventory aggregates movements; it does not enforce stock availability or
transactional isolation. Add validation before applying a movement in a real app.

For backend composition, consult the existing checked HTTP, SQLite, authorization
and logging examples and query the compiler's API signatures. Do not invent
transaction, TLS or distributed APIs from roadmap entries.
