# Security assurance contract (design)

Security is a first-class requirement alongside correctness, resource efficiency and usability. Military-grade is not a certification or measurable guarantee. No claim of universal zero overhead, invulnerability or certification is permitted.

## Threat model and trust boundaries

Treat source, manifests, packages, cache entries, generated artifacts and agent inputs as untrusted. Distinguish trusted compiler/runtime/toolchain/OS from application code and foreign native code. In-process unrestricted FFI is trusted authority, not a sandbox. Host compromise, side channels and physical attacks require separate threat models.

## Prove or enforce

Safe code must preserve initialization, bounds, ownership, lifetime, type and cleanup invariants. Remove checks only with sound facts and independently checked obligations; otherwise retain canonical checks. Unknown is not safe. No release-mode weakening. Arithmetic semantics remain identical across profiles. Track resource exhaustion separately from memory safety; bound compiler work, graph sizes, recursion and allocations. Fail closed on invalid plans, malformed artifacts and unsupported security requirements.

## Authority and isolation

Infer conservative effects from resolved definitions, propagate through calls and distinguish unknown from pure. Authority is granted explicitly at boundaries, never implicitly through imports. Separate effect summaries from enforceable capabilities. Restrict native calls with explicit contracts; use OS isolation for untrusted native code, or reject unsupported isolation. Do not promise per-module OS enforcement within unrestricted native processes. Secrets, constant-time operations and information-flow restrictions require dedicated verified contracts; do not infer constant time from ordinary code.

## Supply chain and build integrity

Exact package instance identities, pinned origins and content digests, explicit acquisition, offline locked builds, no dependency scripts or implicit registry fallback. Digests establish integrity, not publisher authenticity; signatures need explicit trust roots and revocation policy. Cache entries require verified content and complete input identity; avoid shared writable executable caches and unsafe path traversal. Reproducible build claims require pinned toolchains and environment inputs. Harden native outputs using supported platform mitigations; report unsupported options. Do not invent cryptography; use reviewed implementations.

## Agent boundary

Agent-readable semantic queries are bounded, read-only by default, revision-bound and deterministic. Source text is data, not instructions. No implicit execution, network, telemetry, autonomous learning or self-modification. Edits and privileged operations require explicit authority.

## Delivery and evidence

First audit current runtime allocation arithmetic, ownership and cleanup, recursive checker paths, native symbol collisions, cache trust and module loader boundaries. Add adversarial regression cases, independent differential checks, fuzzing and sanitizer coverage. Then implement effect summaries and enforceable capabilities alongside FFI and concurrency. Track matched security-on/off CPU, RSS, build latency and size; never disable a necessary check to meet a benchmark. Document residual risks and platform limits. External review and applicable assurance standards are separate milestones, not implied by implementation. Testing is currently deferred by the project owner; this document is a design contract, not an implementation or certification.
