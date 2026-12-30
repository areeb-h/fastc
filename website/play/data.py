#!/usr/bin/env python3
"""Makes website/home-data.js: the editor's examples, the ways to break them,
what the compiler says of each (shown until fastc-play.wasm has loaded) and
the docs pages for the search. Run it after changing an example or the docs:

    cargo build --release --bin play && python3 data.py
"""
import json
import pathlib
import re
import subprocess
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
SITE = HERE.parent
PLAY = HERE / "target/release/play"
# For each example: what the button says, the text it replaces, and with what.
BREAKS = {
    "errors": [
        ["Forget the error", ' catch t {\n            print("{coffee}: {say(t)}")\n            continue\n        }', ""],
        ["Forget a case", '    Free => "it\'s on the house"\n', ""],
        ["Misspell a name", "say(t)", "sya(t)"],
    ],
    "sort": [
        ["Forget that numbers repeat", "sorted.append(xs.filter(it == pivot))", "sorted.push(pivot)"],
        ["Forget mut", "mut sorted", "sorted"],
    ],
    "web": [
        ["Forget the lost planet", " catch fail Lost(name)", ""],
        ["Ask for a wrong type", "status == 200", 'status == "200"'],
        ["Expect the wrong answer", "status == 404", "status == 500"],
    ],
    "money": [
        ["Lose a cent", "    shares[0] = (bill - each * (people - 1)).fit(9, 2)\n", "    shares[0] = each\n"],
        ["Don’t say how to round", "dinner * 0.125d).round(scale: 2, mode: HalfEven)", "dinner * 0.125d).round()"],
    ],
    "lists": [["Misspell a field", "-s.plays", "-s.play"], ["Forget mut", "mut fans", "fans"]],
    "life": [["Lose the edges", "[(y + dy) % size]", "[y + dy]"], ["Forget what comes back", "    born\n}", "}"]],
}
TITLES = {"errors": "Errors", "sort": "Tests", "web": "Web service", "money": "Money", "lists": "Lists", "life": "Game of Life"}


def play(text: str) -> dict:
    with tempfile.NamedTemporaryFile("w", suffix=".fc") as f:
        f.write(text)
        f.flush()
        return json.loads(subprocess.run([PLAY, f.name], capture_output=True, text=True, check=True).stdout)


def main() -> None:
    examples, saved = [], {}
    for name, breaks in BREAKS.items():
        text = (HERE / f"examples/{name}.fc").read_text().rstrip("\n")
        saved[text] = play(text)
        assert saved[text]["ok"], name
        for label, old, new in breaks:
            assert old in text, (name, label)
            broken = text.replace(old, new, 1)
            saved[broken] = play(broken)
            r = saved[broken]
            assert not r["ok"] or "panic" in r["run"] or any("panic" in t for t in r["tests"]), (name, label)
        examples.append({"id": name, "t": TITLES[name], "code": text, "breaks": breaks})
    for r in saved.values():
        r.pop("tidy", None)
    source = (SITE / "docs/_source/build.py").read_text()
    nav = source[source.index("def make_nav"):]
    docs, group = [], ""
    for line in nav[:nav.index("\ndef ")].splitlines():
        if m := re.match(r'        \("([^"]+)", \[', line):
            group = m[1]
        elif m := re.match(r'            \("([^"]+)", "([^"]+)"\)', line):
            docs.append([m[1], m[2], group])
    data = json.dumps({"ex": examples, "saved": saved, "docs": docs}, ensure_ascii=False, separators=(",", ":"))
    (SITE / "home-data.js").write_text("// Made by website/play/data.py.\nconst DATA=" + data + ";\n")


main()
