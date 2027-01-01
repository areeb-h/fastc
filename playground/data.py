#!/usr/bin/env python3
"""Makes target/site/home-data.js, for z27.dev: the editor's examples, the ways to
break them and what the compiler says of each (shown until fastc-play.wasm
has loaded). build.sh runs it.
"""
import json
import pathlib
import subprocess
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parent
OUT = REPO / "target/site"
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
    data = json.dumps({"ex": examples, "saved": saved}, ensure_ascii=False, separators=(",", ":"))
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "home-data.js").write_text("// Made by playground/data.py.\nconst DATA=" + data + ";\n")


main()
