#!/usr/bin/env python3
"""Snapshot and compare the documented builtin API; no external dependencies."""
import argparse
import json
import subprocess
from pathlib import Path

RECEIVERS = ("str", "int", "float", "byte", "array", "[int]", "[float]", "[str]", "[byte]", "map")

def inventory(binary):
    result = {}
    for receiver in RECEIVERS:
        def query(*flags):
            data = json.loads(subprocess.check_output([binary, "docs", receiver, "--json", *flags], text=True))
            if data.get("status") != "ok":
                raise ValueError(f"discovery failed: {receiver}")
            return data
        names = query()["methods"]
        signatures = query("--signatures")["methods"]
        if len(names) != len(set(names)) or len(signatures) != len({m["name"] for m in signatures}):
            raise ValueError(f"duplicate methods: {receiver}")
        methods = {m["name"]: {k: v for k, v in m.items() if k not in ("name", "example")} for m in signatures}
        if not methods.keys() <= set(names):
            raise ValueError(f"unregistered signature: {receiver}")
        result[receiver] = {name: methods.get(name) for name in sorted(names)}
    return result

def differences(old, new):
    errors = []
    for receiver, methods in old.items():
        for name, signature in methods.items():
            current = new.get(receiver, {})
            if name not in current:
                errors.append(f"removed: {receiver}.{name}")
            elif signature is not None and signature != current[name]:
                errors.append(f"signature changed: {receiver}.{name}")
    return errors

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default="target/debug/fastc")
    parser.add_argument("--baseline", type=Path, default=Path("docs/api-baseline.json"))
    parser.add_argument("--capture", action="store_true")
    args = parser.parse_args()
    current = inventory(args.binary)
    if args.capture:
        with args.baseline.open("x") as out:
            json.dump(current, out, indent=2, sort_keys=True)
            out.write("\n")
        return
    errors = differences(json.loads(args.baseline.read_text()), current)
    if errors:
        raise SystemExit("\n".join(errors))
    print("API compatibility passed (documented signatures only)")

if __name__ == "__main__":
    main()
