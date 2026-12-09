# Fastc engineering roadmap

Status: proposed execution roadmap; accepted ADRs remain authoritative.
Goal: explicit intent, implicit mechanics; predictable native performance,
secure resource handling and compact agent-readable contracts.

| Milestone | Status | Acceptance |
|---|---|---|
| M1 Compiler | Operational subset | Native execution, typed errors, deterministic cleanup |
| M2 Semantic optimization | Targeted defaults validated | Full cross-compiler gate and matched workload measurements |
| M3 Native I/O | Read validated; write pending validation | Fastc executable reads, processes and atomically writes a file with typed failures |
| M4 Modules and packages | Partial module infrastructure | Qualified types, provenance, locked offline dependencies |
| M5 Structured data | Pending | Bounded JSON parser, typed decoding, independent malformed-input oracle |
| M6 Applications | HTTP prototypes | Real HTTP and database application, explicit resource lifetimes |
| M7 Concurrency | Proposed | Bounded tasks, cancellation, cleanup and race tests |
| M8 Agent tooling | Structured diagnostics exist | Revision-bound symbol queries, compact edits, measured token/task cost |
| M9 Self-hosting | Research | Independent parity, reproducible bootstrap; retain Rust where superior |

```mermaid
flowchart TD
 A[Typed source] --> B[Semantic analysis]
 B --> C[Verified optimization]
 C --> D[Native lowering]
 D --> E[Executable]
 F[Native ABI] --> E
 G[Locked packages] --> B
 B --> H[Agent inspection]
 C --> H
```

## Immediate execution batch

1. Validate native atomic replacement and descriptor handling.
2. Specify and implement a narrow native import boundary with explicit
   ownership and typed failures; avoid premature general FFI.
3. Integrate bounded file reads and writes with runtime ownership.
4. Exercise a standalone file-processing program under canonical and auto
   profiles, including missing files, limits and invalid UTF-8.
5. Record actual latency, peak RSS, allocation and binary-size measurements.
6. Finish qualified module types and package identity before expanding libraries.

Current native ABI lives under research/selfhost-abi; it is not yet callable
from Fastc. Parent directories are trusted; atomic replacement is not
durability. No new syntax or performance claims are accepted by this roadmap.

Work in coherent implementation batches, with targeted validation and
milestone acceptance evidence. Do not promote experiments on speculation.

## Execution discipline

Owner direction: continuation means implementation, not a plan-only turn. Batch related changes, commit on the research branch, document actual validation and blockers, and avoid requesting repeated approval. Milestones require executable acceptance evidence; documentation alone does not close them.
