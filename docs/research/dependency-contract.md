# Dependency contract (proposed)

Extends design section 10 and M1 without introducing a package manager now.
The local module milestone must not depend on package infrastructure.

## Separate graphs

Source imports, package requirements, native link inputs and external effects
are distinct graphs. Importing grants no authority and never fetches or runs
code. A module can reference only its own package and explicitly declared
direct dependencies. Transitive packages are not automatically in scope.

## Package resolution

- Resolve only during explicit dependency-management operations. Check/build/run
  use a locked graph offline; missing inputs fail with actionable diagnostics.
- Each locked package records origin, exact version, content digest, direct
  dependency edges and target-relevant native inputs. Names alone are not
  identities. No fallback between private and public registries.
- Prefer one version per package identity in an application graph initially.
  Report conflicting constraints with both dependency paths; never silently
  upgrade, downgrade or select a version based on traversal order.
- Multiple versions, if ever supported, require explicit isolation semantics
  for nominal types, native symbols, resources and effects.
- No install hooks, build scripts, implicit plugins or arbitrary package code
  execution during resolution. Source-only packages initially.
- Hashes establish content identity, not publisher authenticity or safety.
  Origin trust, review, signatures and vulnerability data are separate.
- Lockfile changes are explicit and reviewable. No automatic network access
  during compilation, including for vulnerability checks.

## Bounded graph and resource policy

Deduplicate shared graph nodes by exact identity. Reject cycles with a witness.
Use iterative traversal and explicit limits on graph nodes, edges, depth,
source bytes and resolution work. Limit exhaustion is an error, not a partial
build. Limits are deterministic and configurable only through documented
policy. Do not promise bounded runtime merely from bounded resolution.

Provide dependency path explanations, direct/transitive counts, native inputs
and effect summaries. A future policy may restrict allowed origins, dependency
counts, licenses and effects. Unknown facts remain unknown, not approved.
No automatic rejection solely because a package has many dependencies.

## Compilation and distribution

Compile reachable definitions where semantics permit, reuse exact verified
artifacts, and measure executable size and compile time. Do not claim all
unused native code can be removed. Preserve license and provenance records.
Native libraries, system headers, compiler and linker inputs are part of
reproducibility; a source lock alone does not guarantee identical binaries.
No shared remote artifact cache in the initial design.

## Acceptance

Test diamond graphs, conflicts, cycles, duplicate identities, private-name
shadowing, digest mismatch, missing offline inputs, traversal and symlink
escapes, graph budget exhaustion, deterministic lock ordering and malicious
package hooks that must never execute. Test that importing a package cannot
implicitly grant filesystem or network authority. Actual enforcement needs
a separate effect and OS isolation contract.

Status: proposal; package resolution and capability enforcement are not
implemented. M1 local modules proceed independently.
