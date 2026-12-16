#!/usr/bin/env python3
"""Static supply-chain and workflow checks (docs/security-guidelines.md §6).

Fails when:
- a workflow uses an action by tag or branch instead of a commit SHA;
- a workflow has no top-level `permissions:` or runs on `pull_request_target`;
- a `run:` script expands `${{ github.event.* }}`, `${{ inputs.* }}` or
  `${{ github.head_ref }}` (pass them through `env:` instead);
- Cargo.lock names a package from outside this repository;
- the installer trusts the checksum file's names (`sha256sum -c`) or
  fetches without `--proto '=https'`.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
PINNED = re.compile(r"^[^@\s]+@[0-9a-f]{40}(?:[0-9a-f]{24})?$")
UNTRUSTED = re.compile(r"\$\{\{\s*(github\.event\.|inputs\.|github\.head_ref)")
problems = []


def workflow(path: pathlib.Path) -> None:
    text = path.read_text()
    name = path.relative_to(ROOT)
    if not re.search(r"^permissions:", text, re.M):
        problems.append(f"{name}: no top-level `permissions:`")
    if re.search(r"^\s*pull_request_target\s*:", text, re.M) or "pull_request_target" in text.split("jobs:")[0]:
        problems.append(f"{name}: runs on pull_request_target")
    lines = text.splitlines()
    in_run, run_indent = False, 0
    for number, line in enumerate(lines, 1):
        stripped = line.strip()
        indent = len(line) - len(line.lstrip())
        if in_run and stripped and indent <= run_indent:
            in_run = False
        match = re.match(r"^\s*(?:-\s+)?uses:\s*(\S+)", line)
        if match:
            ref = match.group(1).strip("'\"")
            if not ref.startswith("./") and not ref.startswith("docker://") and not PINNED.match(ref):
                problems.append(f"{name}:{number}: `{ref}` isn't pinned to a commit SHA")
        run = re.match(r"^(\s*)(?:-\s+)?run:\s*(.*)$", line)
        if run:
            run_indent = len(run.group(1))
            if run.group(2) in ("|", ">", "|-", ">-", ""):
                in_run = True
            elif UNTRUSTED.search(run.group(2)):
                problems.append(f"{name}:{number}: a `run:` line expands an untrusted value; pass it through `env:`")
            continue
        if in_run and UNTRUSTED.search(line):
            problems.append(f"{name}:{number}: a `run:` script expands an untrusted value; pass it through `env:`")


for path in sorted((ROOT / ".github" / "workflows").glob("*.y*ml")):
    workflow(path)

lock = (ROOT / "Cargo.lock").read_text()
for number, line in enumerate(lock.splitlines(), 1):
    if line.startswith("source = "):
        problems.append(f"Cargo.lock:{number}: {line} (a crate from outside the repository needs an ADR and SECURITY.md)")

install = (ROOT / "scripts" / "install.sh").read_text()
code = "\n".join(l for l in install.splitlines() if not l.lstrip().startswith("#"))
if "sha256sum -c" in code:
    problems.append("scripts/install.sh: `sha256sum -c` checks whichever file the checksum line names")
for number, line in enumerate(install.splitlines(), 1):
    if re.match(r"^\s*curl\b", line) and "--proto '=https'" not in line:
        problems.append(f"scripts/install.sh:{number}: curl without --proto '=https'")

if problems:
    print("\n".join(problems))
    sys.exit(1)
print("security lint passed: workflows pinned and scoped, no outside crates, installer checks")
