#!/usr/bin/env python3
"""ADR 0065 section 5: every command, language feature and std module has
one level, in docs/capabilities-v1.json, and docs/stability.md, `fastc
--help` and the modules in std/ agree with it. Usage: check-status.py path/to/fastc"""
import json
import re
import subprocess
import sys
from pathlib import Path

LEVELS = {
    "experimental": "Experimental",
    "supported": "Preview",
    "stable": "Stable",
    "in_progress": "In progress",
    "not_available": "Not available",
}
SECTIONS = {"commands": "Commands", "features": "Language features", "std_modules": "Std modules"}


def level(entry):
    return entry["status"] if isinstance(entry, dict) else entry


def listed(text):
    """{section title: {name: level}} from the tables of docs/stability.md."""
    out, section = {}, None
    for line in text.splitlines():
        if line.startswith("## "):
            section = line[3:].strip()
            out.setdefault(section, {})
        m = re.match(r"\|\s*`([^`]+)`\s*\|\s*([^|]+?)\s*\|", line)
        if m and section:
            if m.group(1) in out[section]:
                raise SystemExit(f"docs/stability.md lists `{m.group(1)}` twice under {section}")
            out[section][m.group(1)] = m.group(2)
    return out


def help_levels(binary):
    """{command: experimental?} from `fastc` with no arguments; a command
    shown on several lines must be labelled alike on each."""
    text = subprocess.run([binary], capture_output=True, text=True).stderr
    shown = {}
    for line in text.replace("\\n", "\n").splitlines():
        m = re.match(r"\s+fastc ([a-z-]+)", line)
        if m:
            shown.setdefault(m.group(1), set()).add("experimental" in line)
    return shown


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    caps = json.loads(Path("docs/capabilities-v1.json").read_text())
    pages = listed(Path("docs/stability.md").read_text())
    errors = []
    for key, title in SECTIONS.items():
        page = pages.get(title, {})
        for name, entry in caps[key].items():
            status = level(entry)
            if status not in LEVELS:
                errors.append(f"capabilities-v1.json: {key}.{name} is `{status}`, not one of {', '.join(LEVELS)}")
            elif page.get(name) != LEVELS[status]:
                errors.append(f"docs/stability.md: `{name}` under {title} should be {LEVELS[status]}, found {page.get(name, 'nothing')}")
        for name in page.keys() - caps[key].keys():
            errors.append(f"docs/stability.md: `{name}` under {title} isn't in capabilities-v1.json")
    for module in sorted({p.stem for p in Path("std").glob("*.fc")} - caps["std_modules"].keys()):
        errors.append(f"std/{module}.fc is a std module capabilities-v1.json doesn't list")
    for command, labels in help_levels(sys.argv[1]).items():
        entry = caps["commands"].get(command)
        if entry is None:
            errors.append(f"fastc --help shows `{command}`, which capabilities-v1.json doesn't list")
            continue
        experimental = level(entry) == "experimental"
        if labels != {experimental}:
            errors.append(f"fastc --help: `{command}` is {level(entry)} in capabilities-v1.json, "
                          f"so every line showing it {'needs' if experimental else 'mustn' + chr(39) + 't have'} \"experimental\"")
    if errors:
        print("\n".join(errors))
        raise SystemExit(1)
    total = sum(len(caps[k]) for k in SECTIONS)
    print(f"status: {total} entries agree across capabilities-v1.json, docs/stability.md and fastc --help")


if __name__ == "__main__":
    main()
