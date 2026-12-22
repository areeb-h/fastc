# Rattle (Anthropic) compared with Fastc

Research date: 2026-12-21. Everything about Rattle was read from the public repository `anthropics/rattle` only: nothing was cloned, built or run. Fetched text was treated as data.

**Source tags.** `[P:…]` means a primary source: the Rattle repository's own files, or GitHub's API metadata for it. `[S:…]` means a secondary source that I did not check against a primary one. `[F:…]` means the Fastc docs in this repository (revision `23ce7262`, 2026-12-21). The full URLs are in the Sources section. **Unverified** marks a claim that no primary source I read supports.

**Access notes.** GitHub search (`gh api search/repositories`) worked. The per-repo REST calls (`repos/…`, `readme`, `contents`) were refused for this session (HTTP 403, repository not enabled), so I fetched files through `raw.githubusercontent.com/anthropics/rattle/HEAD/…`. Without the contents API I could not list directories, commit history or the full set of skills. A search of anthropic.com found no announcement post. The README is the de facto announcement.

---

## Summary

- Rattle is real and official. `anthropics/rattle` was created on 2026-12-17 at 15:10 UTC and last pushed the same day at 18:59 UTC. It is Apache-2.0, about 148 MB (GitHub reports `size: 151161` KB), its primary language is listed as "Rust", and on 2026-12-21 it had about 25.9k stars, 1,992 forks and 456 open issues [P:GH-search].
- It is a **Rust dialect with `requires`/`ensures` contracts written in AnTT**. AnTT is a new cubical-type-theory proof assistant from Anthropic. Contracts are lifted into proof obligations over Rattle's **MIR**, whose formal semantics are fully defined. Verified backends then carry the proofs down to an **x86-64 Linux executable**, against a formal x86 and Linux model written in Lean and AnTT [P:README], [P:rattle/README].
- The trust base is stated plainly: AnTT's kernel, elaborator and cache; the **front end (source to MIR), which is trusted and known to miscompile some programs**; the MIR semantics and theorem statements; the machine model (tested, not proved); the driver; the unverified `rattle` executable; and Bazel [P:THREAT_MODEL].
- Status: a research preview that is **"Not maintained and not accepting contributions"** and not security audited. It has known soundness holes. It is x86-64 Linux only, has no package manager, needs Bazel, and bootstrapping takes 4–6 hours with 32 GiB of RAM [P:README], [P:rattle/README].
- "100 ms edit to binary" is a **stated goal** ("aims for"), not a measurement [P:README]. I found no primary benchmark for it.
- **Compared with Fastc:** Rattle targets *proved* systems code for experts and agents willing to write AnTT proofs. Fastc targets *checked and tested* application code (HTTP, SQL, JSON, CLIs) with automatic ownership and very low agent friction. Fastc's safety claims rest on checker facts, sanitizers and differential tests, with a trust base that includes rustc, the whole Fastc checker and emitter, the C runtime and GCC/Clang. Rattle shows what a machine-checked claim looks like, which makes Fastc's wording ("no undefined behaviour, ever", checks the compiler "proves" can't fail) need careful qualification.
- **Best ideas for Fastc**, ranked:
  1. A published threat model that names the trust base.
  2. `requires` preconditions that the checker uses as bounds and range facts, with a runtime-check fallback, extending ADR 0012 and ADR 0118.
  3. `ensures` postconditions, proved or checked at run time in every build (release included, as ADR 0128 decides), and driven by ADR 0101's property tests.
  4. Untrusted producers with a small trusted re-checker for elision facts, building on `crates/nir`.
  5. Agent Skills packaging and red-team audit practice.

---

## What Rattle is (sourced)

### Goals
README, verbatim [P:README]:
- "**Correctness**: Rattle enables end-to-end verification of general-purpose programs, all the way down to their executable's bytes running on the target processor. It includes memory safety by default but scales up to functional correctness proofs of large systems, and it clearly states its assumptions on its environment."
- "**Fast compilation**: Rattle aims for 10x faster debug builds than Rust and fast incremental builds, with less than 100ms from an edit to a binary in incremental mode."
- "**Fast binaries**: … It has a fully verified, self-hosted O3 backend that is competitive with LLVM O3."
- The motivation: "We believe formal verification of programs is a critical technology for enabling the correct and secure development of software when LLMs write most code."

### Repository artifacts [P:README]
| Folder | Contents |
|---|---|
| `rattle/` | compiler, program logic, standard library, examples |
| `antt/` | AnTT dependent type theory and proof assistant |
| `x86-model/` | formal model of x86 processors and Linux processes, in Lean and AnTT |
| `skills/` | two Agent Skills (`skills/rattle/SKILL.md` and `skills/antt/SKILL.md` were fetched; the directory could not be listed) |

### Language design
- **Syntax and types:** follows Rust. "Each value has a single owner, who can lend it to many readers with `&` or to one writer with `&mut`, and the language has structs, enums, pattern matching, generics, traits, closures and `async`" [P:GUIDE]. The borrow checker follows Polonius; "Rattle's syntax, type system, MIR, and standard library all follow Rust's" [P:README].
- **Linear by default:** "Linear (the default): A value must be consumed exactly once". `Drop` types are affine and `Copy` types can be duplicated. Type parameters are linear unless bounded by `T: Drop` [P:GUIDE].
- **Operators need proofs:** no runtime overflow or bounds checks. `a + b`, `a[i]`, `n as u8` and float arithmetic (no NaN) each create a proof obligation. Wrapping is explicit (`wrapping_add`), and NaNs are opted into with `MaybeNan<f64>` [P:GUIDE].
- **A Rust dialect for starting out:** `#![dialect(Rust)]` or `.rs` files. Overflow and out-of-bounds then panic, and Rattle "proves this function safe without any contracts or handwritten proofs". That proves memory safety only [P:GUIDE].
- **Dependent types and ghost code:** contracts are AnTT propositions. Ghost fields carry invariants (`ghost even: { n % 2 ≡ 0 }`), and an `impl Model` maps a type to its mathematical value [P:GUIDE].
- **Effects:** there is no unified effect system. The attributes are `#[never_panics]`, `#[total]` (no panic and terminates, so no IO) and `#[unconfined]` (any IO). A function without a contract does no IO except through its arguments or a static. Unifying these is listed as an open question [P:GUIDE], [P:README].
- **Generics:** "Monomorphization is optional", in the Swift style (dictionary passing or specialization). A function "is only verified once for every type that satisfies its bounds" [P:GUIDE].
- **Other features:** `str`, `[T]` and `dyn Trait` are not types (fat pointers are library structs). Panics abort with SIGILL and there is no unwinding. `Mutex<T, Leveled>` gives deadlock-freedom proofs. Pinning is built into the language (`&pin mut`). It also has `Simd<T, N>`, trait laws (a handwritten `Ord` must prove it is lawful), named impls, closure contracts and a verified `asm fn` [P:GUIDE].
- **Missing:** `static mut`, `union`, `repr(packed)`, `asm!`, `include_bytes!`, procedural macros, build scripts and a package manager. The std cannot start a process and has no `mmap` or `io_uring`. "most of it doesn't have functional contracts yet". There is no line or unwind debug information [P:GUIDE].

### Example programs (verbatim)

From `rattle/third_party/nomicon/tests/programs/vec/vec/src/lib.rt`. The README links it as `rattle/tests/programs/vec/vec/src/lib.rt`, which is a symlink to this file [P:VEC]:

```rattle
    #[total]
    pub fn at(&self, index: usize) -> &T
        requires { index < length self.now }
        ensures { specs.IsAt self.now index result.now }
    {
        unsafe { &*self.buffer.as_ptr().add(index) }
    }
```

There is no bounds check: each caller proves `index < length`, and the `unsafe` block is verified too.

From `rattle/examples/exprc/README.md` (the verified expression compiler, top-level theorem) [P:EXPRC]:

```rattle
pub fn compile(expr: Expr) -> Vec<u8>
    ensures { Prints result (twin.interpret expr) }
{
    link(&evaluate(expr))
}
```

`Prints` is defined against the x86 and Linux model. For every fair execution under its stated launch assumptions, the ELF writes the interpreter's text and exits 0 [P:EXPRC].

### Demos [P:README], [P:ZLIB], [P:RAY]
- **exprc:** a verified compiler from a small expression language to x86 ELF.
- **zlib:** three implementations meet one roughly 500-line reference specification. The fastest includes proved inline AVX-512. It is claimed to decompress about 1.5× as fast as libdeflate ("preliminary", tuned on one Zen 5 processor, held-out set of 42 files, without streaming or preset dictionaries).
- **Ray tracer:** proved from a real-number rendering-equation specification (about 170 lines of AnTT) down to floats, SIMD and threads. It takes 0.9–1.0× Embree's time on large scenes and 1.2–1.6× on small ones. These figures are "preliminary", from "an earlier version of the compiler", and "the benchmark is not included in this repository".
- **AnTT:** "Nearly all of Lean's Mathlib … over 230,000 theorems". A translated proof of the Generalized Riemann Hypothesis (1.4 GB of proof terms) that "has not been peer-reviewed yet".
- **x86 model:** boots Linux to a shell on four processors and runs GCC, Python, Java (with its JIT), nginx and Doom [P:X86].

### Licence
Apache-2.0, "except where a folder's `NOTICE` or license file says otherwise". Copyright 2026 Anthropic PBC [P:README], [P:GH-search].

---

## Verification model

- **What is proved.** Contracts are lifted to proof obligations over MIR. "The compiler turns each function into proof obligations, discharges the routine ones from the borrow checker, and leaves the rest to a tactic or handwritten proof" [P:rattle/README]. Each obligation becomes a generated AnTT record type (`needs.max-needs`), and a proof is a value of that type [P:GUIDE].
- **The guarantee of a verified build** [P:THREAT_MODEL]:
  - no undefined behavior for any input and thread schedule;
  - `main`'s contract holds;
  - the program terminates if `main` is total, no thread is starved and Linux answers.
  - **Not guaranteed:** time, memory use, side channels, and stack or heap exhaustion. "the backend's theorem allows a stack overflow at any call", so "a program that overflows its stack immediately satisfies any contract".
- **How proofs reach machine code.** `IsCompiledFrom` is a refinement theorem: "Every fair run of the executable corresponds to a fair run of its MIR, unless the process is killed", with the same system calls, the same order and the same ending. It applies only to programs whose MIR cannot fault and that have no foreign code [P:BACKEND]. The backend proofs follow CompCert and Concurrent CompCert [P:README].
- **Trusted computing base** [P:THREAT_MODEL], [P:ANTT]:
  - AnTT's kernel, elaborator and cache ("no person has read the kernel line by line");
  - the front end (source to MIR);
  - the MIR semantics, the program logic's definitions and the theorem statements;
  - std contracts, which "rule out heap overflows, use after free, and double frees";
  - the x86 and Linux model (its Lean version is tested, and the AnTT version is assumed equivalent);
  - the driver, the `rattle` executable (which links AnTT and musl), and Bazel with its caches and SHA-256.
  - **Not trusted:** the borrow checker and the proof generator, "since AnTT checks their output".
  - AnTT also has a slow kernel verified via Aeneas. Its model proof is unpublished [P:ANTT].
- **Machine assumptions:**
  - an x86-64-v3 processor, and a kernel that "behaves as Linux 6.18 intends";
  - no debugger attached, and no access to `/proc/self/mem`;
  - fds 0, 1 and 2 open;
  - limited signals and seccomp.
  Nothing checks these at run time [P:THREAT_MODEL], [P:BACKEND].
- **Known holes:**
  - Stale AnTT caches have accepted false statements.
  - Custom axioms can change meaning depending on build order. A false contract was verified this way, under Bazel too.
  - Editing a file during a build.
  - Misleading contracts: `Some LIMIT` in a pattern binds a new variable.
  - Unlinked libraries can have false contracts.
  - The front end "silently miscompiles some programs".
  [P:THREAT_MODEL]
- **FFI:** "Each foreign function's contract becomes an axiom, and one false axiom voids every guarantee." Axioms are printed to `NAME.verdict.axioms` [P:THREAT_MODEL].
- **Testing of the TCB:** the front end was compared against an independent compiler, and the backend was fuzzed against the MIR interpreter. AI agents attacked and audited nearly the whole `rattle/` tree. They found no miscompilation in the verified backend, but about 40 front-end bugs, about 10 FFI bugs and more than a dozen misleading-contract patterns. AnTT's new kernel and elaborator were "written by AI agents in December 2026", and at least five wrong answers have been reported from the kernel, four of them proofs of false (since fixed) [P:THREAT_DETAILS].

---

## Toolchain and status

| Aspect | Finding | Source |
|---|---|---|
| Compiler implementation | Written in Rattle and bootstrapped from AnTT. AnTT runs a small Rattle compiler written in AnTT, then the compiler self-hosts until two O3 builds match byte for byte. AnTT itself is Rust (Cargo) | [P:rattle/README], [P:ANTT] |
| Backend | Its own verified backends, emitting x86-64 ELF directly. "fully verified, self-hosted O3 backend that is competitive with LLVM O3" (claim; I saw no primary benchmark for the general claim) | [P:README] |
| Targets | x86-64 Linux only, no glibc (musl) | [P:README], [P:rattle/README] |
| Compile speed | Goal: 10× faster debug builds than Rust, under 100 ms incremental (**unverified, a goal**). Measured: bootstrap 4–6 h at 12 cores and 32 GiB; rebuilding from an existing compiler about 45 min; first build checking logic and std about 5 min; `.dev` incremental checking takes "seconds" for a small crate (skill); `rattle build --unproved` supports `--incremental` and `--watch` | [P:README], [P:rattle/README], [P:SKILL], [P:GUIDE] |
| Std library | `core`, `alloc`, `std` and allocators (mimalloc-style), "proven safe" except a few modules; few functional contracts | [P:GUIDE], [P:README] |
| Build and packages | Bazel (Bazelisk). "doesn't provide any package registry" | [P:README] |
| Editor | AnTT has `antt lsp` and editor grammars; Rattle has a formatter under `tools/format`. I did not find a Rattle LSP | [P:ANTT], [P:rattle/README] |
| Agent use | "give it the two skills … Agent Skills format". The `rattle` skill sets out a loop (`bazel run //PKG:NAME.dev`, copy goal names, "expect twenty runs or more") and forbids "weakening a contract, strengthening a `requires`, or adding `proved = False` … unless you were asked to". AnTT's solvers favour predictability "for large-scale verification projects consisting primarily of agent-authored code" | [P:README], [P:SKILL], [P:ANTT] |
| Requirements | x86-64 Linux with AVX2, 16 GiB (32 GiB to build), about 10 GB of disk (100 GB for tests), gcc, Bazelisk, rustup | [P:rattle/README] |
| Status | Research preview, unmaintained, no contributions, not security audited, "Please do not use either for production use cases" | [P:README] |
| Repo size and history | About 148 MB. Created and pushed on 2026-12-17. A single "Initial release" commit is reported by [S:search summary]; **unverified** (commits API refused) | [P:GH-search] |

Secondary claims checked: the brief's points match the primary sources: release date, "Rust-like, dependently-typed", `requires`/`ensures`, AnTT, the x86/Linux model, and "not security audited, known holes, unmaintained, no contributions, build from source". The "100 ms" figure is a goal in the README, not a measured result. I did not open mindstudio.ai, analyticsindiamag.com, xiaohu.ai, cellcog.ai or rattlelang.dev. A web search returned further secondary coverage (cryptobriefing, hackernoon, officechai, runtimewire, ai-tldr.dev and others); I did not rely on any of it.

---

## Comparison with Fastc

Fastc sources:
- [F:README]: v0.2.12, Linux x86-64; warm sample build 43.54 ms and cold 0.652 s, one sample, excluding the C toolchain; status "experimental".
- [F:DESIGN]: goals including "No undefined behaviour, ever", with checks under ASan/UBSan.
- [F:SEC]: §4 says checks may be removed "only on a fact the checker proves", with negative tests and debug verification.
- [F:ADR0012], [F:ADR0118]: affine-index bounds elision and per-block overflow checks.
- [F:ADR0066], [F:AGENTS]: borrow and `mut` parameters, regions, `std.memory` linear blocks.
- [F:ADR0117]: `std.par`, P0–P1 implemented.
- [F:ADR0096]: `crates/nir`, research only.

| Dimension | Rattle | Fastc |
|---|---|---|
| Goal and audience | End-to-end verified systems code (kernels, runtimes, codecs) for experts and proof-writing agents [P:README] | Expressive native application language (HTTP, SQL, JSON, CLIs, numeric code) for humans and agents, with "no memory code" [F:README], [F:DESIGN] |
| Surface | Rust dialect plus AnTT contracts, ghost code and linear-by-default types | Helix-like syntax with value semantics and inferred ownership, no `&` or lifetimes [F:DESIGN] |
| Memory safety | **Proved** per program, including `unsafe` code, against MIR semantics [P:rattle/README] | **Checked:** checker facts (ownership, regions, borrow and `mut` parameters, linear `std.memory` blocks) plus runtime checks; **tested** with ASan/UBSan, leak tracking and differential suites [F:SEC] §4, §7 |
| Bounds and overflow | Proof obligation at every operator; no runtime checks in verified code [P:GUIDE] | Runtime checks by default. Removed only where the checker proves the check can't fail (range loops, affine indices; the canonical profile keeps them) [F:ADR0012], [F:ADR0118] |
| Functional correctness | `requires`/`ensures`, invariants, termination, deadlock freedom (leveled locks) | Tests, `assert`, case tables (ADR 0093), proposed property tests (ADR 0101); typed failures; no contracts [F:quickstart] |
| Trust base | AnTT kernel and elaborator, front end, MIR semantics, theorem statements, machine model, driver, Bazel [P:THREAT_MODEL] | rustc and the whole Fastc compiler (parser, checker, every fact producer, C emitter), the C runtime and `std/*.c`, GCC/Clang and libc, system SQLite/libpq [F:README], [F:SEC], [F:ADR0112]. Nothing is re-checked independently |
| Path to machine code | Verified backend with a refinement theorem to an x86/Linux model | Emits C, then GCC/Clang -O2/-O3 (unverified); must avoid C UB before checks [F:SEC] §4 |
| Performance evidence | zlib about 1.5× libdeflate and ray tracer close to Embree (both preliminary); LLVM-O3 parity is a claim | Measured kernels against C and Rust with stated noise (ADR 0118); HTTP qualification; small binaries (22 KiB hello) [F:README] |
| Compile speed | Goal under 100 ms incremental; measured setup costs are in hours | Measured 43.54 ms warm and 0.652 s cold (one sample) [F:README] |
| Concurrency | Threads, `async`, leveled mutexes, proofs under any schedule | `std.par` deterministic data parallelism (P0–P1); structured concurrency design in ADR 0107 |
| Agent ergonomics | Two SKILL.md files; build output lists goals and the facts available; heavy AnTT learning curve; Bazel | `fastc agent` offline guide, `check --json-v1` with alternatives, recipes, `capabilities --json`, `symbols`, `explain resources` [F:AGENTS], [F:README] |
| Install | Build from source, 4–6 h, 32 GiB | One 4.26 MB download with an install script [F:README] |
| Platforms | x86-64 Linux | Linux x86-64 releases [F:README] |
| Maturity | Unmaintained research preview with known soundness holes | Experimental, actively developed, accepts contributions; Preview/experimental labels per feature [F:README] |
| Licence | Apache-2.0 | Apache-2.0 with Runtime Library Exception [F:README] |

**Discussion.**
- **Different problems.** The two hardly compete for the same user today. Rattle asks the programmer, or an agent, to write AnTT specifications and proofs in exchange for a theorem about the executable. Fastc asks for nothing beyond ordinary code and gives checked safety, with panics instead of UB.
- **Safety claims are at different levels.** Fastc's "No undefined behaviour, ever" [F:DESIGN] means the compiler aims to emit only defined C and to panic on errors. The evidence is sanitizers, warnings-as-errors and tests. It is not a theorem, and its trust base includes GCC's optimizer. Fastc's elisions are justified by checker reasoning, a negative test and debug verification [F:SEC] §4. That is sound engineering, but the "proof" is the checker's own code, which is part of the trust base. Rattle explicitly does *not* trust its borrow checker or proof generator, because an independent kernel re-checks them [P:THREAT_MODEL].
- **Rattle's honesty is a benchmark.** Its threat model lists known holes and admits front-end miscompilation. Fastc has a security-guidelines document, but no single page that lists what a user must trust and which classes of bug remain possible.
- **Fastc is ahead on practicality.** It has measured build times in milliseconds (Rattle's are goals), installs in one step, ships a working std for services, and has a richer machine-readable agent interface. Rattle's agent story is two skills plus a proof loop that the skill itself expects to take "twenty runs or more" per goal set.
- **Performance.** Both report numbers against strong baselines. Rattle's headline figures are preliminary and partly not reproducible from the repo (the ray tracer benchmark is absent). Fastc's ADR 0118 publishes its noise bands and baselines. Neither has an independent third-party benchmark.

---

## Ideas for Fastc (ranked)

1. **Publish a threat model and trust-base page** *Published as [docs/threat-model.md](../threat-model.md) (2026-12-22).* (Rattle's `THREAT_MODEL.md` shape: what a build guarantees, what is trusted, known holes, how it was tested).
   - *Extends:* `docs/security-guidelines.md`, `docs/engineering-assurance.md`, `docs/stability.md`.
   - *Cost:* low (documentation).
   - *Risk:* must obey the disclosure rule ([F:SEC] §1): list classes of holes, never unfixed details.
   - *Value:* qualifies "no UB, ever" honestly. It would name GCC/Clang, rustc, the checker's fact producers, the C runtime, FFI/`extern` and resource exhaustion, which the resource-exhaustion contract already covers.
2. **`requires` preconditions as checker facts, with a runtime fallback.**
   - *Design:* allow a small decidable fragment, e.g. `fn at(xs: [int], i: int) requires i >= 0 and i < xs.count()`. At each call site the checker tries to discharge it from its existing range and bounds facts. If it can't, the compiler inserts the check at the call, or at function entry. Inside the callee the precondition becomes a fact that removes bounds checks.
   - *Extends:* ADR 0012 and ADR 0118's affine-index facts, and the range/bounds facts named in [F:SEC] §8.
   - *Cost:* medium (syntax, checker, emitter, tooling, recipes; the language-change contract applies).
   - *Risk:* a security-review path. Unlike Rattle, it must **never** be trusted unchecked, so the fallback keeps Fastc's no-UB promise. It needs negative tests and `--debug` verification, as §4 requires.
3. **`ensures` postconditions, proved or checked at run time in every build,** and used as oracles by ADR 0101 property tests (a generated input whose result breaks an `ensures` fails). *Superseded wording:* this study first proposed checking them only in `--debug` and `fastc test`. ADR 0128 keeps them in release builds too, because later optimizations may rely on a contract, and an unchecked contract would be an assumption.
   - *Cost:* low to medium.
   - *Risk:* a clause the prover cannot prove is checked at run time, so the documentation must not call it "proved"; `fastc explain contracts` says which is which.
   - *Agent value:* agents get a place to write intent that `check --json-v1` can surface and that `symbols --calls` can report, next to today's "callee contracts" (types and failures only) [F:quickstart].
4. **Untrusted producers with a small trusted re-checker** (Rattle's pattern: "the borrow checker and proof generator are not trusted, since AnTT checks their output"). *Now proposed as [ADR 0129](../adr/0129-check-report-and-certificates.md), with a report of every check a program keeps (2026-12-21).*
   - *Design:* emit each elided check's justification as a certificate, e.g. through `fastc explain resources --facts` or a new `--facts-json`. A small, separately written checker re-validates it. Today's debug-build verification is a dynamic version of this.
   - *Extends:* `crates/nir`'s "checked facts (range steps, bounds, every array released once)" [F:ADR0096], [F:AGENTS], and ADR 0032's independent oracle.
   - *Cost:* medium to high.
   - *Risk:* the re-checker must stay small and independent of the checker code, or it adds nothing.
5. **Package `fastc agent` as Agent Skills (SKILL.md).** Adopt the Rattle skill's integrity rule: never get a passing result by weakening an assertion, deleting a test or setting an optimization switch, which mirrors "never report a skipped check as passed" [F:SEC] §7.
   - *Cost:* low.
   - *Extends:* `fastc agent topics` and recipes.
   - Embedded examples must keep passing `crates/cli/tests/embedded_examples.rs`.
6. **Red-team audits by agents, recorded as Rattle records its testing** (counts of programs tried, what was found and fixed). Targets: the checker's ownership, region and bounds facts, the C emitter's elisions, and `std.http`/`std.json`.
   - *Cost:* low to medium.
   - *Risk:* results must be published only after fixes ([F:SEC] §1).
7. **Ideas to borrow later, not adopt now:**
   - leveled locks for deadlock freedom (for ADR 0107's shared state);
   - type invariants as ghost facts (e.g. `NonEmpty` arrays feeding bounds facts);
   - Swift-style optional monomorphization, where compile time matters.
8. **Verified compilation pieces: not recommended now.** A verified backend is a multi-year effort. A cheaper partial step is translation validation of one narrow pass, e.g. comparing NIR-lowered C against the C backend, which `cargo test -p fastc_nir` already does by testing. Using CompCert as an optional C compiler would add a verified C-to-asm step, but CompCert's licence is not open source for commercial use and it would cost performance. It would also leave Fastc's own front end trusted. Mention it only as an option.

**Threats and positioning.**
- Next to Rattle, wording such as "checks the compiler **proves** can't fail" (ADR 0012) and "No undefined behaviour, ever" reads as stronger than the evidence. Prefer "checker-proven fact (not machine-checked)", and state the GCC/Clang dependency.
- **Evidence Fastc would need to keep its claims credible:**
  - the trust-base page (idea 1);
  - per-elision negative tests plus debug verification, already required, published as a coverage table;
  - fuzz and differential results with counts;
  - an independent re-check of elision facts (idea 4).
- **Positioning that holds up:** Fastc is the *practical, checked* option, with millisecond builds, no proof burden, and a service-ready std with HTTP, SQL, JSON and secrets. Rattle is the *proved* option, for experts or heavy agent proof effort. Rattle's "Rust dialect without contracts gets memory-safety proofs" [P:GUIDE] is the closest overlap, and also the biggest threat: if Rattle later became maintained and easy to install, a proved-safe Rust dialect would undercut "checks like Rust" positioning.

---

## Open questions

- Is the under-100 ms incremental edit-to-binary goal met anywhere, and on which workloads? No primary measurement was found.
- Where is the evidence for "O3 backend … competitive with LLVM O3"? Only per-demo comparisons were found (zlib, ray tracer).
- How many skills are in `skills/`, and what does the commit history look like? Neither was verifiable because directory listing and the commits API were refused. Granting this session read access to `anthropics/rattle` (add_repo) would allow `contents` and `commits` calls.
- Does Anthropic plan any maintained successor? The README says "Not maintained". No anthropic.com post was found.
- How large is the trusted front end in lines of code, compared with Fastc's checker? Not measured.
- For Fastc: which of today's elisions (ADR 0012 range loops, ADR 0118 affine indices, NB-D stores, `restrict` behind the overlap test) already have a negative test *and* debug verification? A table would back up idea 1.
- The GRH translation claim is not peer-reviewed. It is irrelevant to Fastc, but should not be repeated as fact.

---

## Sources with URLs

**Primary (Rattle repository; fetched 2026-12-21 via raw.githubusercontent.com, HEAD of `main`)**
- [P:GH-search] GitHub REST `search/repositories?q=rattle org:anthropics` (metadata: created_at, pushed_at, size, licence, stars, forks, language) — https://api.github.com/search/repositories?q=rattle+org:anthropics ; repo page https://github.com/anthropics/rattle
- [P:README] https://raw.githubusercontent.com/anthropics/rattle/HEAD/README.md
- [P:rattle/README] https://raw.githubusercontent.com/anthropics/rattle/HEAD/rattle/README.md
- [P:GUIDE] https://raw.githubusercontent.com/anthropics/rattle/HEAD/rattle/docs/GUIDE.md
- [P:THREAT_MODEL] https://raw.githubusercontent.com/anthropics/rattle/HEAD/rattle/docs/THREAT_MODEL.md
- [P:THREAT_DETAILS] https://raw.githubusercontent.com/anthropics/rattle/HEAD/rattle/docs/THREAT_MODEL_DETAILS.md
- [P:BACKEND] https://raw.githubusercontent.com/anthropics/rattle/HEAD/rattle/compiler/backend/refinement/README.md
- [P:VEC] https://raw.githubusercontent.com/anthropics/rattle/HEAD/rattle/third_party/nomicon/tests/programs/vec/vec/src/lib.rt (target of the symlink `rattle/tests/programs/vec/vec/src/lib.rt`)
- [P:EXPRC] https://raw.githubusercontent.com/anthropics/rattle/HEAD/rattle/examples/exprc/README.md
- [P:ZLIB] https://raw.githubusercontent.com/anthropics/rattle/HEAD/rattle/examples/zlib/README.md
- [P:RAY] https://raw.githubusercontent.com/anthropics/rattle/HEAD/rattle/examples/ray_tracer/README.md
- [P:ANTT] https://raw.githubusercontent.com/anthropics/rattle/HEAD/antt/README.md
- [P:X86] https://raw.githubusercontent.com/anthropics/rattle/HEAD/x86-model/README.md
- [P:SKILL] https://raw.githubusercontent.com/anthropics/rattle/HEAD/skills/rattle/SKILL.md and https://raw.githubusercontent.com/anthropics/rattle/HEAD/skills/antt/SKILL.md

**Secondary (not relied on for any fact above, except where marked)**
- [S:search summary] Web search result summaries citing: https://cryptobriefing.com/anthropic-rattle-rust-like-language-ai-verification/ , https://hackernoon.com/rattle-vs-rust-anthropics-new-programming-language-proves-code-correct-down-to-the-x86-bytes , https://officechai.com/ai/anthropic-releases-rattle-a-rust-like-language-built-to-prove-ai-written-code-is-correct/ , https://runtimewire.com/article/anthropic-makes-rust-like-rattle-public-as-an-unmaintained-research-preview , https://ai-tldr.dev/releases/anthropic-rattle-language/ , https://aiweekly.co/alerts/anthropic-releases-rattle-verified-rust-like-systems-language , https://fourweekmba.com/ai-anthropic-open-sources-rattle-17-days-after-amodeis-essay/
- Search of anthropic.com for an announcement: no matching page found (results included https://www.anthropic.com/research and unrelated posts).
- Named in the brief but not opened: mindstudio.ai, analyticsindiamag.com, xiaohu.ai, cellcog.ai, rattlelang.dev (independent, non-Anthropic).

**Fastc (local, read-only checkout this repository, revision 23ce7262)**
- [F:README] README.md
- [F:AGENTS] AGENTS.md
- [F:DESIGN] docs/design.md
- [F:SEC] docs/security-guidelines.md
- [F:quickstart] docs/agent-quickstart.md
- [F:ADR0012] docs/adr/0012-*.md (checks the compiler proves can't fail)
- [F:ADR0118] docs/adr/0118-loop-bounds-and-overflow-blocks.md
- [F:ADR0066] docs/adr/0066-systems-and-memory.md
- [F:ADR0096] docs/adr/0096-native-code-generation.md
- [F:ADR0117] docs/adr/0117-std-par.md
- [F:ADR0112] docs/adr/0112-replacing-rust.md
- ADR 0101 (property tests, proposed), ADR 0032 (independent oracle) in docs/adr/
