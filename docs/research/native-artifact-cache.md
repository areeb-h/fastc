# Native artifact cache

Status: proposed; implementation and validation pending.

## Contract

A cache hit must be observationally equivalent to a fresh native build under
the same supported build inputs. A miss may cost time but must not change
program semantics. Cache entries are disposable, not source of truth.

## Current limitations

The run cache uses generated C, mode, embedded runtime hash, compiler command
name and flags. Runtime objects use runtime contents, flags and compiler
command name. A compiler replacement under the same name can reuse stale
artifacts. Build bypasses the executable cache. Concurrent misses duplicate
work. Existing files are trusted. The 64-bit DefaultHasher is not a stable
persistent format or collision-resistant identity.

## Staged implementation

1. Introduce a versioned cache identity module. Capture resolved compiler
   path and executable identity, target, ordered flags, runtime contents and
   generated C. Account for relevant environment and working directory.
   Compiler wrappers, subordinate tools, system headers and libraries are
   additional dependencies; do not claim hermeticity from driver identity.
2. Establish a supported toolchain boundary. If dependency identity cannot
   be established, bypass persistent reuse rather than assume equivalence.
   Measure identity discovery overhead separately.
3. Use canonical length-delimited key encoding and a reviewed digest
   implementation or exact input manifest comparison. Do not rely on a
   short hash alone for correctness. Preserve the std-only dependency policy.
4. Publish complete artifacts atomically. Failed builds must not publish
   entries. Distinguish executable and runtime object namespaces.
5. Coordinate concurrent misses with bounded waiting and crash recovery.
   Never remove a live builder's lock merely because a timer expired.
6. Reuse compatible artifacts for build as well as run, preserving executable
   permissions and output replacement semantics. Keep debug path semantics.
7. Measure cold, warm and concurrent builds before selecting defaults.

## Validation

Test changed source, runtime, compiler replacement, ordered flags, build
mode, target, environment and working directory; malformed or incomplete
entries; concurrent writers; failed compilation and interrupted publication.
Verify actual execution and failure diagnostics, not merely key differences.
Measure compiler invocations, wall time and cache size. Keep the existing
full semantic oracle unchanged.

## Trust boundary

A cache is local trusted build state, not a sandbox. Do not execute artifacts
from an untrusted shared directory. Integrity checks alone do not establish
authenticity. Remote/shared cache support is out of scope.

## Exit criteria

Validated correctness and measured benefit on representative programs.
Do not delay modules indefinitely for cache sophistication. Separate
compilation will require dependency identities beyond this single-unit design.

Remote validation is currently blocked; no implementation milestone is
considered validated solely because a commit was pushed.
