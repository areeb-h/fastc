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

## Advanced reference recipes

These are extracted from the existing agent reference; the standalone copies
still require local validation. HTTP examples use in-process request handling,
not a listening socket. Credentials are demonstration values only.

| Name | Expected behavior |
|---|---|
| typed_routes | Statuses 200, 404, 200 |
| authorization | Statuses 401, 401, 200; demo token only |
| credentials | Password verification true, signed value user:1 |
| json_roundtrip | Typed record encoding and defaults on decode |
| api_views | Only id, email and createdAt appear in JSON |
| generic_interfaces | Areas 3.0 and 13.0 |
| expense_report | food 40; travel 40 |
| pipelines | 24 |

Use `fastc agent recipes --json` for names and source byte sizes, then
`fastc agent recipe NAME` for source. The catalog does not certify execution.
