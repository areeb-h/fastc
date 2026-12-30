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
BREAKS = {'errors':[["Forget the error",' catch f => return why(f)',''],["Forget a case",'    Nothing => "nothing to pay"\n',''],["Mix text and number",'"{left} cents left"','left + " cents left"']],
'web':[["Forget the missing book",' catch fail Gone(id)',''],["Ask for a wrong type",'status == 200','status == "200"'],["Expect the wrong answer",'status == 404','status == 500']],
'money':[["Add half a cent",'= 149.95d','= 149.955d'],["Don’t say how to round",'scale: 2, mode: HalfEven','']],
'lists':[["Forget mut",'mut totals','totals'],["Misspell a field",'it.cents','it.cent']],
'fizz':[["Forget the rest",'    _ => "{n}"\n',''],["Expect the wrong answer",'== "FizzBuzz"','== "Fizz"']]}
TITLES = {"errors": "Errors", "web": "Web service", "money": "Money", "lists": "Lists", "fizz": "Tests"}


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
            assert not r["ok"] or any("panic" in t for t in r["tests"]), (name, label)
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
