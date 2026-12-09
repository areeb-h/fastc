# Semantic dependency linking (proposal)

Extends dependency-contract.md. Preserve package flexibility without requiring
physical duplication. This is not a claim of unrestricted compatibility or
general program equivalence.

## Layers

Resolve locked package instances and explicit import edges first. Preserve
provenance, nominal definition identity, interface, resolved environment,
effects and representation independently. Never substitute a package merely
because its API resembles another. No network or execution during resolution.

Build a definition-level reachability graph after type checking. Preserve
observable roots, including foreign exports, callbacks and address identity
where supported. Keep logical identities even if physical code is shared.

## Bounded sharing

Start with exact canonical lowered bodies under identical ABI, target,
representation, resolved references, failure behavior and effect contracts.
Compare exact canonical encodings after hash lookup; hashes are not proofs.
Use an independent verifier for any later nontrivial equivalence rule.
Unknown facts, recursive equivalence, observable address identity, mutable
state and foreign effects default to separate implementations unless proven
safe. No general equivalence solver or unbounded search. Preserve debug
locations, error traces, licensing and provenance; location-sensitive code
must not merge unless the observable location contract is preserved.

## Native coexistence

Try ordinary linking for compatible inputs. Future explicit adapters may
namespace relocatable symbols when verified, or isolate incompatible native
components behind a typed process boundary. Never silently change an
in-process call into IPC: latency, failure, handles, callbacks, permissions
and lifecycle differ. Some native components cannot coexist under their
contracts; report the reason. Isolation is not automatically a sandbox.

## Resource policy

Use bounded deterministic analysis and canonical fallback. Distinguish
resolution failure from optional optimization budget exhaustion: the latter
keeps valid separate implementations. No mandatory daemon, remote service,
model or runtime dispatch. Measure build time, RSS, executable size, startup,
runtime and agent task costs. Retain exact provenance and explain sharing
and rejection decisions. No automatic dependency upgrades.

## Delivery

M1 local modules and stable identities first. Then definition reachability,
exact implementation sharing prototype, independent negative tests, and
matched measurements. Package resolution and native isolation follow their
own ADRs. Do not delay the HTTP/JSON/SQLite milestone for advanced linking.
No implementation or validation claims are made by this proposal.
