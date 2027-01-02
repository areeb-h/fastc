#!/usr/bin/env python3
"""Random programs that must do the same in every build.

Each program is made from a seed and mixes records, sums, optionals,
arrays, maps, closures, errors, secrets, regions and in-place changes, with
values shared and changed at random. It prints what it computes, and it is
run as each of the builds below: another output, exit code or panic, or any
sanitizer report, is a miscompilation. With --wasm the same work also runs
in a browser build under node.

usage: scripts/fuzz-programs.py [--fastc PATH] [--seconds N | --count N]
           [--seed N] [--jobs N] [--builds N] [--wasm] [--out DIR]

`--seed N --count 1` makes one program again. The compiler needs the
research controls (a default `cargo build`). Needs gcc and clang; --wasm
needs wasm-ld and node. No external packages.
"""
import argparse
import concurrent.futures
import json
import os
from pathlib import Path
import random
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
CONTROLS = ("FASTC_FORCE_RESUMABLE", "FASTC_FORCE_SECRET", "FASTC_OPT_PROFILE", "FASTC_STRICT")
# name, C compiler, flags of `fastc build`, environment. The first is what
# the others are compared with. Not FASTC_STRICT: it refuses harmless
# warnings, as of a loop that never reads its item, which these programs
# are full of.
BUILDS = (
    ("gcc debug", "gcc", ["--debug"], {}),
    ("gcc release", "gcc", [], {}),
    ("clang release", "clang", [], {}),
    ("gcc canonical", "gcc", [], {"FASTC_OPT_PROFILE": "canonical"}),
    ("gcc frames", "gcc", [], {"FASTC_FORCE_RESUMABLE": "yield"}),
    ("clang secret debug", "clang", ["--debug"], {"FASTC_FORCE_SECRET": "1"}),
)
RUN_WASM = """const fs=require('fs');
const x=new WebAssembly.Instance(new WebAssembly.Module(fs.readFileSync(process.argv[2])),{}).exports;
const input=Buffer.from('Work\\nn=0');
const at=x.fc_wasm_input(input.length);new Uint8Array(x.memory.buffer,at,input.length).set(input);
let code;try{code=x.fc_wasm_run()}catch(_){code=x.fc_wasm_status()}
const n=x.fc_wasm_out_len()>>>0;
process.stdout.write(Buffer.from(new Uint8Array(x.memory.buffer,x.fc_wasm_out_ptr(),n)));
// A trap after growing near the 64 MiB a page may use is that limit, not a fault.
process.exit(code===101&&n===0&&x.memory.buffer.byteLength>48*1024*1024?77:code);
"""

# Types are tuples: ("int",), ("str",), ("bool",), ("dec",), ("arr", T),
# ("opt", T), ("map", T), ("rec", i), ("sum", i), ("secret",).
INT, STR, BOOL, DEC, SECRET = ("int",), ("str",), ("bool",), ("dec",), ("secret",)
WORDS = ["", "a", "bc", "é", "longer text that is stored in a block of its own", "日本", "x,y,z", "Ab1"]


class Gen:
    def __init__(self, seed):
        self.r = random.Random(seed)
        self.n = 0
        self.records, self.sums, self.fns = [], [], []
        for _ in range(self.r.randint(2, 3)):
            self.records.append([self.type(2) for _ in range(self.r.randint(1, 4))])
        for _ in range(2):
            self.sums.append([[self.field() for _ in range(self.r.randint(0, 2))] for _ in range(self.r.randint(2, 3))])

    def name(self, stem="v"):
        # `_`, or the checker refuses a program that never reads one.
        self.n += 1
        return f"_{stem}{self.n}"

    # A name in a pattern matches only an optional that has a value, so a
    # variant holds one only inside something else.
    def field(self):
        t = self.type(1)
        return ("arr", t) if t[0] == "opt" else t

    def type(self, depth):
        kinds = ["int"] * 3 + ["str"] * 3 + ["bool", "dec"]
        if depth > 0:
            kinds += ["arr"] * 3 + ["opt"] * 2 + ["map", "secret"]
            kinds += ["rec"] * (2 if self.records else 0) + ["sum"] * (2 if self.sums else 0)
        k = self.r.choice(kinds)
        if k in ("arr", "opt", "map"):
            inner = self.type(depth - 1)
            while k == "opt" and inner[0] == "opt":
                inner = self.type(depth - 1)
            return (k, inner)
        if k == "rec":
            return (k, self.r.randrange(len(self.records)))
        if k == "sum":
            return (k, self.r.randrange(len(self.sums)))
        return (k,)

    def show_type(self, t):
        k = t[0]
        if k == "arr":
            return f"[{self.show_type(t[1])}]"
        if k == "opt":
            return f"{self.show_type(t[1])}?"
        if k == "map":
            return f"{{str: {self.show_type(t[1])}}}"
        return {"int": "int", "str": "str", "bool": "bool", "dec": "decimal[18, 2]", "secret": "Secret[str]"}.get(k) or f"{'R' if k == 'rec' else 'S'}{t[1]}"

    # An expression of type `t` over the variables of `scope` ((name, type,
    # mutable) each).
    def expr(self, t, scope, depth):
        r = self.r
        have = [n for n, ty, _ in scope if ty == t]
        if have and r.random() < (0.45 if depth > 0 else 0.8):
            return r.choice(have)
        reads = [f"{n}.f{i}" for n, ty, _ in scope if ty[0] == "rec" for i, f in enumerate(self.records[ty[1]]) if f == t]
        if reads and r.random() < 0.35:
            return r.choice(reads)
        if depth > 0 and r.random() < 0.3:
            made = self.compound(t, scope, depth - 1)
            if made:
                return made
        return self.literal(t, scope, depth)

    def literal(self, t, scope, depth):
        r, k = self.r, t[0]
        sub = lambda ty: self.expr(ty, scope, depth - 1)
        if k == "int":
            return str(r.choice([0, 1, 2, 3, 7, 10, 63, 64, 65, 255, 1000, r.randint(0, 99999)]))
        if k == "str":
            if depth > 0 and r.random() < 0.4:
                return f"[{json.dumps(r.choice(WORDS), ensure_ascii=False)}, {sub(STR)}].join(\"-\")"
            return json.dumps(r.choice(WORDS), ensure_ascii=False)
        if k == "bool":
            return r.choice(["true", "false"])
        if k == "dec":
            return self.typed(f"{r.randint(0, 9999)}.{r.randint(0, 99):02}d", t)
        if k == "secret":
            return f"Secret({sub(STR)})"
        if k == "arr":
            if depth > 0 and r.random() < 0.25:
                return f"[{sub(t[1])}].repeat({r.choice([0, 1, 3, 9, 130])})"
            return self.typed("[" + ", ".join(sub(t[1]) for _ in range(r.randint(0, 3) if depth > 0 else 1)) + "]", t)
        if k == "opt":
            return self.typed("none" if r.random() < 0.3 else sub(t[1]), t)
        if k == "map":
            keys = r.sample(["k", "a", "zz", "é"], r.randint(0, 3) if depth > 0 else 1)
            return self.typed("{" + ", ".join(f"\"{key}\": {sub(t[1])}" for key in keys) + "}", t)
        if k == "rec":
            return f"R{t[1]}({', '.join(sub(f) for f in self.records[t[1]])})"
        v = r.randrange(len(self.sums[t[1]]))
        fields = self.sums[t[1]][v]
        return f"S{t[1]}V{v}" + (f"({', '.join(sub(f) for f in fields)})" if fields else "")

    # `[]`, `none` and a decimal take their type from a function's parameter.
    def typed(self, text, t):
        self.idents = getattr(self, "idents", {})
        name = self.idents.setdefault(t, f"as{len(self.idents)}")
        return f"{name}({text})"

    def compound(self, t, scope, depth):
        r, k = self.r, t[0]
        e = lambda ty: self.expr(ty, scope, depth)
        forms = [lambda: self.choose(t, scope, depth), lambda: self.call(t, scope, depth)]
        arrays = [(n, ty) for n, ty, _ in scope if ty == ("arr", t)]
        if arrays:
            n = r.choice(arrays)[0]
            forms.append(lambda: f"(if {n}.count() > 0 then {n}[{n}.count() - 1] else {self.literal(t, scope, 0)})")
        if any(ty == ("opt", t) for _, ty, _ in scope):
            forms.append(lambda: f"({e(('opt', t))} catch {self.literal(t, scope, 0)})")
        if any(ty == ("map", t) for _, ty, _ in scope) and t[0] != "opt":
            forms.append(lambda: f"({e(('map', t))}.get(\"{r.choice(['k', 'a', 'q'])}\") catch {self.literal(t, scope, 0)})")
        if k == "int":
            a = r.choice(["+", "-", "*"])
            forms += [
                lambda: f"(({e(INT)} {a} {e(INT)}) % 100003)",
                lambda: f"({e(INT)} // {r.randint(2, 9)})",
                lambda: f"{e(STR)}.count()",
                lambda: f"{e(('arr', INT))}.map(it % 1000).sum()",
                lambda: f"{e(('arr', self.type(1)))}.count()",
                lambda: f"{e(('arr', INT))}.map(it % 1000).filter(it > {r.randint(0, 50)}).reduce(0, (a, b) => (a * 3 + b) % 10007)",
                lambda: f"{e(SECRET)}.reveal().byte_count()",
            ]
        if k == "bool":
            forms += [lambda: f"({e(INT)} {r.choice(['<', '<=', '==', '!='])} {e(INT)})", lambda: f"({e(STR)} == {e(STR)})",
                      lambda: f"({e(BOOL)} {r.choice(['and', 'or'])} {e(BOOL)})", lambda: f"(not {e(BOOL)})"]
        if k == "str":
            forms += [lambda: f"[{e(STR)}, {e(STR)}].join(\"\")", lambda: f"{e(STR)}.upper()", lambda: f"{e(STR)}.split(\",\").join(\";\")",
                      lambda: f"\"<{{{self.plain(scope)}}}>\"", lambda: f"{e(SECRET)}.reveal()"]
        if k == "arr":
            x = self.name("x")
            inner = scope + [(x, t[1], False)]
            forms += [
                lambda: f"{e(t)}.map({x} => {self.expr(t[1], inner, depth)})",
                lambda: f"{e(t)}.filter({x} => {self.expr(BOOL, inner, depth)})",
                lambda: f"{e(t)}.repeat(2)",
                lambda: f"{e(t)}[..0]",
            ]
        if k == "rec":
            i = r.randrange(len(self.records[t[1]]))
            forms.append(lambda: f"({e(t)} with (f{i}: {e(self.records[t[1]][i])}))")
        return r.choice(forms)()

    def plain(self, scope):
        names = [n for n, ty, _ in scope if ty in (INT, STR, BOOL, DEC)]
        return self.r.choice(names) if names else "1"

    def choose(self, t, scope, depth):
        sums = [(n, ty) for n, ty, _ in scope if ty[0] == "sum"]
        if sums and self.r.random() < 0.6:
            n, ty = self.r.choice(sums)
            arms = []
            for v, fields in enumerate(self.sums[ty[1]]):
                names = [self.name("m") for _ in fields]
                inner = scope + [(m, f, False) for m, f in zip(names, fields)]
                arms.append(f"S{ty[1]}V{v}" + (f"({', '.join(names)})" if names else "") + f" => {self.expr(t, inner, depth)}")
            return f"(match {n} {{\n" + "\n".join(arms) + "\n})"
        return f"(if {self.expr(BOOL, scope, depth)} then {self.expr(t, scope, depth)} else {self.expr(t, scope, depth)})"

    def call(self, t, scope, depth, fails=None):
        fns = [f for f in self.fns if f[2] == t]
        if not fns:
            return None
        name, params, _, can_fail = self.r.choice(fns)
        text = f"{name}({', '.join(self.expr(p, scope, depth) for p in params)})"
        if not can_fail:
            return text
        if fails:
            return text + "?"
        return f"({text} catch {self.literal(t, scope, 0)})"

    def block(self, scope, depth, out, pad, fails, loop):
        r, scope = self.r, list(scope)
        for _ in range(r.randint(1, 5 if depth else 2)):
            muts = [(n, ty) for n, ty, m in scope if m]
            roll = r.random()
            if roll < 0.35 or not muts:
                t, n, mutable = self.type(2), self.name(), r.random() < 0.55
                e = None
                passes = [f[2] for f in self.fns if f[3]]
                if fails and passes and r.random() < 0.6:
                    t = r.choice(passes)
                    e = self.call(t, scope, 1, fails)
                out.append(f"{pad}{'mut ' if mutable else ''}{n}: {self.show_type(t)} = {e or self.expr(t, scope, 2)}")
                scope.append((n, t, mutable))
            elif roll < 0.7:
                self.change(*r.choice(muts), scope, out, pad)
            elif roll < 0.8 and depth:
                out.append(f"{pad}if {self.expr(BOOL, scope, 1)} {{")
                self.block(scope, depth - 1, out, pad + "    ", fails, loop)
                if r.random() < 0.5:
                    out.append(f"{pad}}} else {{")
                    self.block(scope, depth - 1, out, pad + "    ", fails, loop)
                out.append(f"{pad}}}")
            elif roll < 0.92 and depth:
                x, t = self.name("x"), self.type(1)
                over = f"0..{r.randint(1, 4)}" if r.random() < 0.4 else self.expr(("arr", t), scope, 1)
                t = INT if over.startswith("0..") else t
                over = over if t == INT and over.startswith("0..") else f"{over}.take(4)"
                out.append(f"{pad}for {x} in {over} {{")
                self.block(scope + [(x, t, False)], depth - 1, out, pad + "    ", fails, True)
                out.append(f"{pad}}}")
            elif fails:
                out.append(f"{pad}if {self.expr(BOOL, scope, 1)} {{ fail {r.choice(['Broken(' + self.expr(STR, scope, 1) + ')', 'Lost(' + self.expr(SECRET, scope, 1) + ', ' + self.expr(INT, scope, 1) + ')'])} }}")
            elif loop:
                out.append(f"{pad}if {self.expr(BOOL, scope, 1)} {{ {r.choice(['break', 'continue'])} }}")
        return scope

    def change(self, n, t, scope, out, pad):
        r, k = self.r, t[0]
        e = lambda ty: self.expr(ty, scope, 1)
        if k == "arr" and r.random() < 0.8:
            out.append(r.choice([
                lambda: f"{pad}{n}.push({e(t[1])})",
                lambda: f"{pad}if {n}.count() > 0 {{ {n}[0] = {e(t[1])} }}",
                lambda: f"{pad}{n}.append({e(t)})",
                lambda: f"{pad}{n}.truncate({r.randint(0, 3)})",
            ])())
        elif k == "int" and r.random() < 0.35:
            # Now and then a panic: every build must stop at the same place.
            out.append(r.choice([f"{pad}{n} = {n} // ({e(INT)} % 3)", f"{pad}{n} = {n} * 9000000000000000 * {e(INT)}",
                                 f"{pad}{n} = [1, 2, 3][{e(INT)} % 5]"]))
        elif k == "map" and r.random() < 0.8:
            out.append(f"{pad}{n}[\"{r.choice(['k', 'a', 'new'])}\"] = {e(t[1])}")
        elif k == "rec" and r.random() < 0.7:
            i = r.randrange(len(self.records[t[1]]))
            f = self.records[t[1]][i]
            if f[0] == "arr" and r.random() < 0.6:
                out.append(f"{pad}{n}.f{i}.push({e(f[1])})")
            else:
                out.append(f"{pad}{n}.f{i} = {e(f)}")
        else:
            out.append(f"{pad}{n} = {self.expr(t, scope, 2)}")

    def function(self, i):
        r = self.r
        params = [self.type(2) for _ in range(r.randint(1, 3))]
        ret, fails, name = self.type(2), r.random() < 0.6, f"f{i}"
        scope = [(f"p{j}", t, False) for j, t in enumerate(params)]
        out = [f"fn {name}({', '.join(f'p{j}: {self.show_type(t)}' for j, t in enumerate(params))}) -> {self.show_type(ret)}{' fails Broken | Lost' if fails else ''} {{"]
        if r.random() < 0.2:
            kept, inner = self.name(), self.name()
            made = self.expr(("arr", INT), scope, 1)
            out += [f"    mut {kept}: [int] = []", f"    region scratch {{", f"        {inner} = {made}.map(it % 977)", f"        {kept} = {inner}.copy()", "    }"]
            scope.append((kept, ("arr", INT), True))
        scope = self.block(scope, 2, out, "    ", fails, False)
        out += [f"    {self.expr(ret, scope, 2)}", "}"]
        self.fns.append((name, params, ret, fails))
        return "\n".join(out)

    # Statements adding the parts of `v` to `out`: a Secret isn't printable.
    def show(self, v, t, out, pad):
        k = t[0]
        if k == "secret":
            out.append(f"{pad}out.push({v}.reveal())")
        elif k in ("int", "str", "bool", "dec"):
            out.append(f"{pad}out.push(\"{{{v}}}\")")
        elif k == "arr":
            x = self.name("s")
            out += [f"{pad}out.push(\"[\")", f"{pad}for {x} in {v} {{"]
            self.show(x, t[1], out, pad + "    ")
            out += [f"{pad}}}", f"{pad}out.push(\"]\")"]
        elif k == "opt":
            x = self.name("s")
            out.append(f"{pad}if let {x} = {v} {{")
            self.show(x, t[1], out, pad + "    ")
            out.append(f"{pad}}} else {{ out.push(\"none\") }}")
        elif k == "map":
            x, y = self.name("s"), self.name("s")
            out.append(f"{pad}for ({x}, {y}) in {v}.pairs() {{")
            out.append(f"{pad}    out.push({x})")
            self.show(y, t[1], out, pad + "    ")
            out.append(f"{pad}}}")
        elif k == "rec":
            out.append(f"{pad}show_r{t[1]}(out, {v})")
        else:
            out.append(f"{pad}show_s{t[1]}(out, {v})")

    def program(self, wasm):
        r = self.r
        fns = [self.function(i) for i in range(r.randint(3, 7))]
        work = ["fn work() -> str {", "    mut out: [str] = []"]
        for name, params, ret, fails in self.fns:
            for _ in range(2):
                v = self.name()
                call = f"{name}({', '.join(self.expr(p, [], 2) for p in params)})"
                if fails:
                    work += [f"    if let {v} = attempt_{name}(out, {', '.join(self.expr(p, [], 2) for p in params)}) {{"]
                    self.show(v, ret[1] if ret[0] == "opt" else ret, work, "        ")
                    work.append("    }")
                else:
                    work.append(f"    {v} = {call}")
                    self.show(v, ret, work, "    ")
                work.append("    out.push(\"|\")")
        work += ["    out.join(\" \")", "}"]
        attempts = []
        for name, params, ret, fails in self.fns:
            if not fails:
                continue
            inner = self.show_type(ret[1] if ret[0] == "opt" else ret)
            args = "".join(f", p{j}: {self.show_type(t)}" for j, t in enumerate(params))
            attempts.append(f"""fn attempt_{name}(out: mut [str]{args}) -> {inner}? {{
    {name}({', '.join(f'p{j}' for j in range(len(params)))}) catch e {{
        match e {{
            Broken(why) => out.push("broken {{why}}")
            Lost(key, at) => {{
                out.push("lost {{at}}")
                out.push(key.reveal())
            }}
        }}
        return none
    }}
}}""")
        shows = []
        for i, fields in enumerate(self.records):
            body = [f"fn show_r{i}(out: mut [str], v: R{i}) {{", "    out.push(\"(\")"]
            for j, f in enumerate(fields):
                self.show(f"v.f{j}", f, body, "    ")
            shows.append("\n".join(body + ["    out.push(\")\")", "}"]))
        for i, variants in enumerate(self.sums):
            body = [f"fn show_s{i}(out: mut [str], v: S{i}) {{", "    match v {"]
            for j, fields in enumerate(variants):
                names = [self.name("s") for _ in fields]
                body.append(f"        S{i}V{j}" + (f"({', '.join(names)})" if names else "") + " => {")
                body.append(f"            out.push(\"V{j}\")")
                for n, f in zip(names, fields):
                    self.show(n, f, body, "            ")
                body.append("        }")
            shows.append("\n".join(body + ["    }", "}"]))
        types = [f"type R{i}({', '.join(f'f{j}: {self.show_type(f)}' for j, f in enumerate(fs))})" for i, fs in enumerate(self.records)]
        for i, vs in enumerate(self.sums):
            types.append(f"type S{i} = " + " | ".join(f"S{i}V{j}" + (f"({', '.join(f'a{n}: {self.show_type(f)}' for n, f in enumerate(fs))})" if fs else "") for j, fs in enumerate(vs)))
        types += ["type Broken(why: str)", "type Lost(key: Secret[str], at: int)"]
        idents = [f"fn {n}(x: {self.show_type(t)}) -> {self.show_type(t)} = x" for t, n in getattr(self, "idents", {}).items()]
        head = "import std.secret.{Secret}\n" + ("import std.html\n" if wasm else "")
        body = "\n\n".join(types + idents + shows + fns + attempts + ["\n".join(work)])
        if wasm:
            return f"{head}\n{body}\n\nclient view Work(n: int) {{\n    state seen = \"\"\n    input(type: \"text\", value: bind seen)\n    p {{ \"{{work()}}\" }}\n}}\n\nfn main() {{\n    print(html.render_view(Work(n: 0)))\n}}\n"
        return f"{head}\n{body}\n\nfn main() {{\n    print(work())\n}}\n"


def run(cmd, env=None, limit=60):
    full = {k: v for k, v in os.environ.items() if k not in CONTROLS}
    full.update(env or {})
    try:
        out = subprocess.run(cmd, env=full, stdin=subprocess.DEVNULL, capture_output=True, timeout=limit)
    except subprocess.TimeoutExpired:
        return 124, "", f"timed out after {limit} s"
    return out.returncode, out.stdout.decode(errors="replace"), out.stderr.decode(errors="replace")


def paragraph(page):
    return page.partition("<p>")[2].partition("</p>")[0]


def one(seed, opts, base):
    """("ok" | "refused" | "failed", what happened) for one seed. The first
    line of what happened is printed, in a public log at night: it says
    which build and exit code, never what a program or compiler wrote."""
    d = Path(tempfile.mkdtemp(prefix=f"p{seed}-", dir=base))
    try:
        src = d / "p.fc"
        src.write_text(Gen(seed).program(False))
        code, _, err = run([opts.fastc, "check", str(src)])
        if code != 0:
            return ("refused" if code == 1 and "error:" in err else "failed"), f"check: exit {code}\n{err[:3000]}"
        want = None
        for name, cc, flags, env in BUILDS[:opts.builds]:
            env = {**env, "CC": cc, "FASTC_CACHE": str(d / "cache"), "UBSAN_OPTIONS": "halt_on_error=1"}
            exe = d / "exe"
            code, _, err = run([opts.fastc, "build", *flags, str(src), "-o", str(exe)], env, 300)
            if code != 0:
                return "failed", f"{name}: the build failed\n{err[:3000]}"
            code, out, err = run([str(exe)], env)
            panic = "\n".join(l for l in err.splitlines() if l.startswith("panic"))
            clean = code == 0 and not err or code == 101 and panic
            if not clean:
                return "failed", f"{name}: exit {code}\n{err[:3000]}"
            want = want or (code, out, panic)
            if (code, out, panic) != want:
                return "failed", f"{name}: exit {code}, {BUILDS[0][0]}: exit {want[0]}\n--- {name}\n{out[:1500]}{panic}\n--- {BUILDS[0][0]}\n{want[1][:1500]}{want[2]}"
        if opts.wasm:
            page = d / "page.fc"
            page.write_text(Gen(seed).program(True))
            (d / "run.js").write_text(RUN_WASM)
            exe, wasm = d / "exe", d / "page.wasm"
            env = {"FASTC_CACHE": str(d / "cache")}
            for cmd in ([opts.fastc, "build", str(page), "-o", str(exe)], [opts.fastc, "ui", "wasm", str(page), "-o", str(wasm)]):
                code, _, err = run(cmd, env, 300)
                if code != 0:
                    return "failed", f"{' '.join(cmd[1:3])}: the build failed\n{err[:3000]}"
            native, browser = run([str(exe)]), run(["node", str(d / "run.js"), str(wasm)])
            if browser[0] == 77 and native[0] == 0:
                return "refused", "wasm: out of a page's memory"
            same = native[0] == browser[0] != 124 and (native[0] != 0 or paragraph(native[1]) == paragraph(browser[1]) != "")
            if not same:
                return "failed", f"wasm: exit {browser[0]}, native: exit {native[0]}\n--- wasm\n{browser[1][:1500]}{browser[2][:500]}\n--- native\n{native[1][:1500]}{native[2][:500]}"
        return "ok", ("panicked" if want[0] else "")
    finally:
        shutil.rmtree(d, ignore_errors=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--fastc", default=str(ROOT / "target/debug/fastc"))
    p.add_argument("--seconds", type=int, default=0)
    p.add_argument("--count", type=int, default=0)
    p.add_argument("--seed", type=int, default=int(time.time()) * 1000)
    p.add_argument("--jobs", type=int, default=os.cpu_count() or 2)
    p.add_argument("--wasm", action="store_true")
    p.add_argument("--builds", type=int, default=len(BUILDS), help="only the first N builds")
    p.add_argument("--out", default="target/fuzz-programs", help="where failing programs are kept")
    p.add_argument("--print", action="store_true", help="print the program of --seed and stop")
    opts = p.parse_args()
    if opts.print:
        print(Gen(opts.seed).program(opts.wasm))
        return 0
    if not opts.seconds and not opts.count:
        opts.seconds = 60
    keep = Path(opts.out)
    keep.mkdir(parents=True, exist_ok=True)
    totals = {"ok": 0, "refused": 0, "failed": 0}
    panicked, end = 0, time.time() + opts.seconds if opts.seconds else None
    print(f"seeds from {opts.seed}")
    with tempfile.TemporaryDirectory(prefix="fastc-fuzz-") as base, concurrent.futures.ThreadPoolExecutor(opts.jobs) as pool:
        seeds = iter(range(opts.seed, opts.seed + opts.count) if opts.count else range(opts.seed, opts.seed + 10**9))
        running = {}
        while True:
            while len(running) < opts.jobs and (end is None or time.time() < end) and totals["failed"] < 20:
                seed = next(seeds, None)
                if seed is None:
                    break
                running[pool.submit(one, seed, opts, base)] = seed
            if not running:
                break
            for f in concurrent.futures.wait(running, return_when=concurrent.futures.FIRST_COMPLETED).done:
                seed = running.pop(f)
                kind, what = f.result()
                totals[kind] += 1
                panicked += what == "panicked"
                if kind != "ok":
                    (keep / f"{seed}.fc").write_text(Gen(seed).program(False))
                    (keep / f"{seed}.txt").write_text(what)
                    print(f"{kind} {seed}: {what.splitlines()[0] if what else ''}", flush=True)
    print(f"{totals['ok']} programs the same in {min(opts.builds, len(BUILDS)) + opts.wasm} builds ({panicked} of them panics), {totals['refused']} refused by the checker, {totals['failed']} failed")
    # A generator that writes programs the checker refuses tests nothing.
    if totals["failed"] or totals["ok"] == 0 or totals["refused"] * 20 > totals["ok"]:
        print(f"fuzz-programs failed; programs are in {keep}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
