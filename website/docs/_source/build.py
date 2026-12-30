#!/usr/bin/env python3
"""Build the Fastc documentation site (website/docs/).

    python3 website/docs/_source/build.py [--fastc PATH] [--no-run]

Reads the hand-written pages in website/docs/_source/pages/, the checked
examples in website/docs/examples/, and asks the installed compiler for
everything it can say about itself: its version, `fastc capabilities
--json`, `fastc --help`, `fastc docs std.MODULE --json` and `--source`,
`fastc docs RECEIVER --json --signatures`, `fastc agent recipes` and
`fastc agent recipe NAME`. It writes one folder per version
(website/docs/vX.Y.Z/), website/docs/versions.json, the redirects in
website/docs/index.html and website/docs/latest/, and the docs part of
website/sitemap.xml.

Every example is checked with `fastc check`; examples marked `run` are run
and their real output is put on the page; `test` ones are run with
`fastc test`. Any failure, any ```fastc fence in a page (use @example),
and any link to a page or anchor that doesn't exist stops the build.
Only the Python standard library is used.

A new release: build with its compiler. The new vX.Y.Z/ folder becomes
latest; folders of earlier builds stay as they are and are listed in the
version switcher as full docs. Releases with no folder link to their
release notes. Older pages fetch ../versions.json, so they show a banner
pointing to the latest docs.
"""
from __future__ import annotations

import argparse
import hashlib
import html
import json
import os
import re
import shutil
import subprocess
import sys
from dataclasses import dataclass, field
from pathlib import Path

HERE = Path(__file__).resolve().parent
DOCS = HERE.parent                       # website/docs
WEBSITE = DOCS.parent                    # website
REPO = WEBSITE.parent
PAGES = HERE / "pages"
EXAMPLES = DOCS / "examples"
ASSETS = HERE / "assets"
GITHUB = "https://github.com/areeb-h/fastc"
SITE = "https://z27.dev"

STATUS_LABEL = {
    "stable": ("Stable", "stable"),
    "supported": ("Preview", "preview"),
    "experimental": ("Experimental", "experimental"),
    "in_progress": ("In progress", "progress"),
    "not_available": ("Not available", "na"),
}

STD_MODULES_ORDER = [
    "fs", "process", "io", "json", "http", "html", "action", "log", "secret",
    "auth", "crypto", "sql", "sqlite", "postgres", "uuid", "time", "math",
    "par", "memory", "net",
]
# The same modules as the menu groups them; a module in none of them, or in two, is an error.
STD_GROUPS = [
    ("Web and data", ["http", "html", "action", "json"]),
    ("Databases", ["sql", "sqlite", "postgres"]),
    ("Files and programs", ["fs", "process", "io", "net", "log"]),
    ("Security", ["secret", "auth", "crypto"]),
    ("Numbers, time and memory", ["math", "time", "uuid", "par", "memory"]),
]
assert sorted(m for _, g in STD_GROUPS for m in g) == sorted(STD_MODULES_ORDER)
# Modules programs can't import, described on another page.
STD_ELSEWHERE = {"property": "{ROOT}language/tests.html#property-tests"}
STD_BLURB = {
    "action": "HTML form actions: tokens that tie a form to a session",
    "auth": "Passwords, random tokens and values signed for a purpose",
    "crypto": "Hashes, HMAC, Argon2id, random bytes, constant-time compare",
    "fs": "Whole files, and what is at a path",
    "html": "Escaping, HTML documents and server-rendered views",
    "http": "HTTP/1.1 servers, route tables, guards and responses",
    "io": "Bounded reads of standard input",
    "json": "Typed JSON encoding and decoding",
    "log": "Checked, structured operational logs",
    "math": "Float functions from the C library, and constants",
    "memory": "Owned blocks allocated and freed by the program",
    "net": "Non-blocking TCP sockets and a poller",
    "par": "Data-parallel map, sum and reduce with sequential results",
    "postgres": "PostgreSQL through libpq, with verified TLS",
    "process": "Arguments, environment variables and options",
    "secret": "Secret[T]: values that can't be printed, logged or sent",
    "sql": "What every database engine shares: Sql, Value, SqlError",
    "sqlite": "SQLite databases, migrations and typed queries",
    "time": "Wall clock, monotonic clock, durations and RFC 3339",
    "uuid": "UUIDs of every RFC 9562 version, held by value",
}
RECEIVERS = ["str", "int", "float", "decimal", "byte", "array", "map", "Block"]

# Examples of each std module shown on its reference page, after the API.
# mode: run (check, run, show output), check (check only), test.
STD_EXAMPLES: dict[str, list[tuple[str, str]]] = {}

# ---------------------------------------------------------------- nav ---

# (section title, [(page id, title)]). A page id is its path under the
# version folder without .html; "index" is the docs home. Pages whose id
# starts with "std/" or "reference/releases/" or is listed in GENERATED are
# made by this script; the rest come from pages/<id>.md.
def builtin_nav() -> list[tuple[str, str]]:
    names = {"str": "str", "int": "int", "float": "float", "decimal": "decimal", "byte": "byte",
             "array": "Arrays [T]", "map": "Maps {K: V}", "Block": "Block[T]"}
    return [(f"builtins/{r.lower()}", names[r]) for r in RECEIVERS]


NAV: list[tuple[str, list[tuple[str, str]]]] = []  # filled in main()


# The tabs under the header: an area's sidebar holds only its own sections.
AREAS: list[tuple[str, str, list[str]]] = [
    ("Start", "Install it, write a program, see the loop", ["Getting started"]),
    ("Language", "Types, errors, memory and everything between", ["The basics", "How it works", "Going further", "Bytes and C"]),
    ("Guides", "Whole tasks, from a web service to a Docker image", ["Web services", "Data", "Programs", "Shipping"]),
    ("Library", "Modules and built-in types, from the compiler itself", ["Standard library", "Web and data", "Databases", "Files and programs", "Security", "Numbers, time and memory", "Built-in types"]),
    ("Tools", "Commands, editors and AI assistants", ["Everyday tools", "For AI assistants and editors"]),
    ("Reference", "Levels, grammar and what changed", ["Reference"]),
]


def area_of(section: str) -> tuple[str, str, list[str]]:
    return next(a for a in AREAS if section in a[2])


def make_nav(releases: list[str]) -> None:
    NAV.clear()
    NAV.extend([
        ("Getting started", [
            ("index", "Introduction"),
            ("getting-started/install", "Install"),
            ("getting-started/first-program", "Your first program"),
            ("getting-started/workflow", "The development loop"),
            ("getting-started/projects", "Projects and fastc.toml"),
            ("getting-started/tour", "A tour in ten programs"),
        ]),
        ("The basics", [
            ("language/basics", "Basics"),
            ("language/types", "Values and types"),
            ("language/strings", "Strings and bytes"),
            ("language/collections", "Arrays, maps and tuples"),
            ("language/records", "Records"),
            ("language/sum-types", "Sum types and match"),
            ("language/functions", "Functions and lambdas"),
            ("language/errors", "Errors, optionals and catch"),
            ("language/output", "Output and panics"),
            ("language/modules", "Modules and imports"),
            ("language/tests", "Tests and property tests"),
        ]),
        ("How it works", [
            ("language/how-memory-works", "How memory works"),
            ("language/how-waiting-works", "How concurrency works"),
        ]),
        ("Going further", [
            ("language/ownership", "Ownership and memory"),
            ("language/generics", "Generics"),
            ("language/interfaces", "Interfaces and operators"),
            ("language/type-clauses", "Sealed, opaque and JSON views"),
            ("language/sql", "SQL in the language"),
            ("language/views", "Declarative views"),
        ]),
        ("Bytes and C", [
            ("language/systems", "Blocks, layouts and bytes"),
            ("language/c-interop", "Calling C"),
        ]),
        ("Web services", [
            ("guides/http", "HTTP servers and route tests"),
            ("guides/json", "Working with JSON"),
            ("guides/auth", "Passwords and signed tokens"),
        ]),
        ("Data", [
            ("guides/databases", "Databases"),
            ("guides/files", "Files and the environment"),
        ]),
        ("Programs", [
            ("guides/cli", "Command-line tools"),
            ("guides/logging", "Logging and secrets"),
            ("guides/parallelism", "Parallel loops with std.par"),
            ("guides/recipes", "Recipe catalog"),
        ]),
        ("Shipping", [
            ("guides/docker", "Docker and deployment"),
            ("guides/performance", "Performance"),
        ]),
        ("Standard library", [("std/index", "Overview")]),
        *((name, [(f"std/{m}", f"std.{m}") for m in mods]) for name, mods in STD_GROUPS),
        ("Built-in types", builtin_nav()),
        ("Everyday tools", [
            ("tools/cli", "Command reference"),
            ("tools/editors", "Editor support (VS Code)"),
            ("tools/packages", "Packages"),
            ("tools/environment", "Environment variables"),
        ]),
        ("For AI assistants and editors", [
            ("tools/agents", "AI agents"),
            ("tools/diagnostics", "Diagnostics and --json-v1"),
            ("tools/symbols-docs", "Symbols and API discovery"),
            ("tools/explain", "Inspecting the compiler"),
        ]),
        ("Reference", [
            ("reference/security", "How secure is Z27?"),
            ("reference/status", "Feature status"),
            ("reference/grammar", "Keywords and operators"),
            ("reference/releases/index", "Release notes"),
        ] + [(f"reference/releases/{v}", f"{v}") for v in releases[:0]] + [
            ("reference/roadmap", "Roadmap (proposals)"),
        ]),
    ])


# ------------------------------------------------------------ compiler ---

class Compiler:
    def __init__(self, path: str):
        self.path = path
        self.cache_dir = None

    def run(self, *args: str, cwd: Path | None = None, timeout: int = 120,
            env: dict | None = None) -> subprocess.CompletedProcess:
        e = dict(os.environ)
        e.setdefault("NO_COLOR", "1")
        e["TERM"] = "dumb"
        if env:
            e.update(env)
        return subprocess.run([self.path, *args], cwd=cwd, capture_output=True,
                              text=True, timeout=timeout, env=e, stdin=subprocess.DEVNULL)

    def out(self, *args: str) -> str:
        p = self.run(*args)
        if p.returncode != 0:
            raise SystemExit(f"fastc {' '.join(args)} failed:\n{p.stdout}{p.stderr}")
        return p.stdout

    def json(self, *args: str):
        return json.loads(self.out(*args))


# ------------------------------------------------------------ highlight ---

FASTC_KEYWORDS = {
    "fn", "type", "interface", "if", "else", "then", "do", "while", "for", "in",
    "break", "continue", "return", "fail", "fails", "match", "catch", "assert",
    "mut", "export", "import", "extern", "link", "const", "and", "or", "not",
    "with", "region", "transaction", "predicate", "sync",
}
FASTC_CONTEXT = {"test", "panics", "as", "sealed", "opaque", "literal", "without",
                 "layout", "table", "borrow", "database", "read", "serializable",
                 "snapshot", "view", "client", "state", "bind", "drop", "ptr", "out",
                 "lock_timeout", "statement_timeout"}
FASTC_TYPES = {"int", "float", "decimal", "bool", "str", "byte", "i8", "i16", "i32", "i64",
               "u16", "u32", "u64", "cstr", "c_int", "c_uint", "c_long",
               "c_ulong", "c_double", "size_t", "ssize_t"}
FASTC_CONST = {"true", "false", "none", "it", "self"}
SQL_KW = set("""select from where and or not insert into values update set delete
join left right inner outer on order group by having limit offset returning as is
null in like escape exists distinct case when then else end with union all asc desc
create table primary key default integer text real blob strict references
count for skip locked nowait begin commit index unique if drop alter add column
coalesce cast""".split())

TOKEN_RE = re.compile(r"""
 (?P<raw>\"\"\"[\s\S]*?\"\"\")
|(?P<str>"(?:\\.|[^"\\\n])*")
|(?P<com>\#[^\n]*)
|(?P<byte>'(?:\\x[0-9A-Fa-f]{2}|\\.|[^'\\\n])')
|(?P<num>\b(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|[0-9][0-9_]*(?:\.[0-9][0-9_]*)?(?:d|[eE][+-]?[0-9_]+)?)\b)
|(?P<id>[A-Za-z_][A-Za-z0-9_]*)
|(?P<op>\.\.\.|\.\.=|\.\.|=>|->|//=?|<<=?|>>=?|[+\-*/%&|^=<>!]=?|[?~@])
|(?P<ws>\s+)
|(?P<other>.)
""", re.X)


def esc(s: str) -> str:
    return html.escape(s, quote=False)


def span(cls: str, text: str) -> str:
    return f'<span class="{cls}">{esc(text)}</span>'


def hl_string(s: str) -> str:
    """A "…" string: escapes and {holes} highlighted, holes recursively."""
    out = ['<span class="str">']
    i, n = 0, len(s)
    buf = ""
    while i < n:
        c = s[i]
        if c == "\\" and i + 1 < n:
            out.append(esc(buf)); buf = ""
            out.append(span("esc", s[i:i + 2])); i += 2; continue
        if s.startswith("{{", i) or s.startswith("}}", i):
            out.append(esc(buf)); buf = ""
            out.append(span("esc", s[i:i + 2])); i += 2; continue
        if c == "{":
            depth, j = 1, i + 1
            while j < n and depth:
                if s[j] == "{": depth += 1
                elif s[j] == "}": depth -= 1
                j += 1
            out.append(esc(buf)); buf = ""
            inner = s[i + 1:j - 1]
            out.append('<span class="interp">{</span></span>' + highlight_fastc(inner)
                       + '<span class="str"><span class="interp">}</span>')
            i = j; continue
        buf += c; i += 1
    out.append(esc(buf) + "</span>")
    return "".join(out)


def hl_sql(body: str) -> str:
    out = []
    for m in re.finditer(r"(--[^\n]*)|('(?:''|[^'])*')|(\$\([^)]*\)|\$[A-Za-z_][A-Za-z0-9_.]*)|(@\{[^}]*\})|([A-Za-z_][A-Za-z0-9_]*)|(\d+(?:\.\d+)?)|([\s\S])", body):
        com, s, param, splice, word, num, other = m.groups()
        if com: out.append(span("com", com))
        elif s: out.append(span("str", s))
        elif param: out.append(span("param", param))
        elif splice: out.append(span("param", splice))
        elif word:
            out.append(span("kw", word) if word.lower() in SQL_KW else esc(word))
        elif num: out.append(span("num", num))
        else: out.append(esc(other))
    return "".join(out)


def _balanced(src: str, i: int) -> int:
    """src[i] == '{'; index just past the matching '}' (SQL text: no nesting
    rules beyond braces)."""
    depth, j = 0, i
    while j < len(src):
        if src[j] == "{": depth += 1
        elif src[j] == "}":
            depth -= 1
            if depth == 0:
                return j + 1
        j += 1
    return len(src)


def highlight_fastc(src: str) -> str:
    out: list[str] = []
    pos = 0
    toks = []
    for m in TOKEN_RE.finditer(src):
        toks.append((m.lastgroup, m.group(), m.start(), m.end()))
    k = 0
    prev_sig = ""      # previous significant token text
    while k < len(toks):
        kind, text, start, end = toks[k]
        if start < pos:
            k += 1; continue
        nxt = ""
        for kk in range(k + 1, len(toks)):
            if toks[kk][0] != "ws":
                nxt = toks[kk][1]; break
        if kind == "raw":
            out.append(span("str", text))
        elif kind == "str":
            out.append(hl_string(text))
        elif kind == "com":
            out.append(span("com", text))
        elif kind == "byte":
            out.append(span("str", text))
        elif kind == "num":
            out.append(span("num", text))
        elif kind == "id":
            # sql { … } and predicate bodies: SQL until the matching brace.
            if text == "sql" or (text == "predicate" and prev_sig in ("", "\n")):
                rest = src[end:]
                if text == "sql":
                    m = re.match(r"(\s+[a-z_][a-z0-9_]*)?(\s*)\{", rest)
                else:
                    m = re.match(r"(\s+[a-z_][a-z0-9_]*\([^)]*\))(\s*)\{", rest)
                if m:
                    brace = end + m.end() - 1
                    close = _balanced(src, brace)
                    out.append(span("kw", text))
                    if m.group(1):
                        out.append(highlight_fastc(m.group(1)) if text == "predicate" else esc(m.group(1)))
                    out.append(esc(m.group(2)) + "{")
                    out.append(hl_sql(src[brace + 1:close - 1]))
                    out.append("}")
                    pos = close
                    prev_sig = "}"
                    k += 1
                    continue
            if text in FASTC_KEYWORDS:
                out.append(span("kw", text))
            elif text in FASTC_CONTEXT and _contextual(text, prev_sig, nxt):
                out.append(span("kw", text))
            elif text in FASTC_TYPES:
                out.append(span("ty", text))
            elif text in FASTC_CONST:
                out.append(span("cst", text))
            elif text in ("print", "eprint", "panic") and nxt == "(":
                out.append(span("fn", text))
            elif text[0].isupper():
                out.append(span("ty", text))
            elif nxt == "(" or (nxt == "[" and prev_sig in ("fn",)):
                out.append(span("fn", text))
            else:
                out.append(esc(text))
        elif kind == "op":
            out.append(span("op", text))
        else:
            out.append(esc(text))
        if kind != "ws":
            prev_sig = text
        elif "\n" in text:
            prev_sig = "\n"
        pos = end
        k += 1
    return "".join(out)


def _contextual(word: str, prev: str, nxt: str) -> bool:
    if word == "test":
        return prev in ("", "\n") and nxt.startswith('"')
    if word == "panics":
        return nxt.startswith('"')
    if word == "as":
        return True
    if word in ("sealed", "opaque", "literal", "table", "layout", "without"):
        return prev in (")", "sealed", "opaque", "literal", "\n") or (word in ("layout", "without") and nxt == "(" and prev in (")", "sealed", "opaque"))
    if word == "borrow":
        return prev == ":"
    if word == "database":
        return prev in ("", "\n")
    if word in ("read", "serializable", "snapshot"):
        return prev in ("transaction", "read")
    if word in ("lock_timeout", "statement_timeout"):
        return True
    if word in ("view", "client"):
        return prev in ("", "\n", "export", "client")
    if word == "state":
        return prev in ("", "\n")
    if word in ("drop", "ptr"):
        return True
    if word == "out":
        return prev == ":"
    return False


def highlight_shell(src: str) -> str:
    out = []
    for line in src.split("\n"):
        if line.startswith("$ "):
            body = line[2:]
            parts = re.split(r"(\s+)", body)
            h = []
            first = True
            for p in parts:
                if not p or p.isspace():
                    h.append(p); continue
                if first:
                    h.append(span("fn", p)); first = False
                elif p.startswith("#"):
                    idx = body.index(p)
                    h.append(span("com", p))
                elif p.startswith("-"):
                    h.append(span("op", p))
                else:
                    h.append(esc(p))
            out.append('<span class="prompt">$ </span>' + "".join(h))
        elif line.lstrip().startswith("#"):
            out.append(span("com", line))
        else:
            out.append(esc(line))
    return "\n".join(out)


def highlight_generic(src: str, lang: str) -> str:
    if lang in ("sh", "shell", "bash", "console"):
        return highlight_shell(src)
    if lang in ("fastc", "fc"):
        return highlight_fastc(src)
    if lang == "sql":
        return hl_sql(src)
    if lang == "toml":
        out = []
        for line in src.split("\n"):
            m = re.match(r"^(\s*)(\[[^\]]*\])(.*)$", line)
            if m:
                out.append(esc(m.group(1)) + span("ty", m.group(2)) + esc(m.group(3))); continue
            m = re.match(r'^(\s*)([A-Za-z0-9_.-]+)(\s*=\s*)(.*)$', line)
            if m:
                val = m.group(4)
                vm = re.match(r'^("[^"]*")(.*)$', val)
                v = (span("str", vm.group(1)) + esc(vm.group(2))) if vm else span("num", val) if re.match(r"^[\d.]+$|^true$|^false$", val) else esc(val)
                out.append(esc(m.group(1)) + span("fn", m.group(2)) + esc(m.group(3)) + v); continue
            out.append(span("com", line) if line.strip().startswith("#") else esc(line))
        return "\n".join(out)
    if lang == "json":
        return re.sub(r'(&quot;|")((?:\\.|[^"\\])*)("(\s*:)?)', lambda m: span("fn" if m.group(4) else "str", '"' + html.unescape(m.group(2)) + '"') + (m.group(4) or ""), esc(src)) if False else _hl_json(src)
    return esc(src)


def _hl_json(src: str) -> str:
    out = []
    for m in re.finditer(r'("(?:\\.|[^"\\])*")(\s*:)?|(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)|(true|false|null)|([\s\S])', src):
        s, colon, num, lit, other = m.groups()
        if s:
            out.append(span("fn" if colon else "str", s) + (colon or ""))
        elif num: out.append(span("num", num))
        elif lit: out.append(span("cst", lit))
        else: out.append(esc(other))
    return "".join(out)


# -------------------------------------------------------------- markdown ---

def slugify(text: str) -> str:
    t = re.sub(r"<[^>]+>", "", text)
    t = html.unescape(t).lower()
    t = re.sub(r"[`*_~]", "", t)
    t = re.sub(r"[^a-z0-9\s.-]", "", t)
    t = re.sub(r"[\s.]+", "-", t.strip())
    return t.strip("-") or "section"


@dataclass
class Page:
    id: str
    title: str
    section: str = ""
    description: str = ""
    status: list[str] = field(default_factory=list)   # feature keys / levels
    body: str = ""                 # HTML
    toc: list[tuple[int, str, str]] = field(default_factory=list)
    source: str = ""               # repository path for "Edit on GitHub"
    source_kind: str = "edit"      # edit | view
    search: list[dict] = field(default_factory=list)
    ids: set[str] = field(default_factory=set)
    links: list[str] = field(default_factory=list)
    status_html: str = ""


class Ctx:
    """Shared state the converter needs: the compiler, capabilities and the
    example runner."""
    def __init__(self, fastc: Compiler, caps: dict, run_examples: bool):
        self.fastc = fastc
        self.caps = caps
        self.run_examples = run_examples
        self.examples_used: dict[str, str] = {}
        self.failures: list[str] = []
        self.example_runs = 0


def status_badge(level: str, small: bool = False, title: str = "") -> str:
    label, cls = STATUS_LABEL.get(level, (level, "na"))
    t = f' title="{esc(title)}"' if title else ""
    return f'<span class="badge {cls}{" sm" if small else ""}"{t}>{label}</span>'


def feature_level(caps: dict, key: str) -> tuple[str, str]:
    """(level, where) for a capabilities key: a feature, std module or
    command."""
    if ":" in key:
        sect, name = key.split(":", 1)
    else:
        sect, name = "features", key
    table = caps.get({"feature": "features", "features": "features", "std": "std_modules",
                      "cmd": "commands", "command": "commands"}.get(sect, sect), {})
    v = table.get(name)
    if v is None:
        raise KeyError(f"capabilities has no {sect} entry `{name}`")
    lvl = v if isinstance(v, str) else v.get("status")
    return lvl, name


def badges_for(caps: dict, keys: list[str]) -> str:
    by: dict[str, list[str]] = {}
    for k in keys:
        lvl, name = feature_level(caps, k)
        by.setdefault(lvl, []).append(name)
    head = "".join(status_badge(lvl, True) for lvl in by)
    rows = "".join(f'<p>{STATUS_LABEL.get(lvl, (lvl,))[0]} in <code>fastc capabilities --json</code>:</p><div>'
                   + "".join(f"<code>{esc(n)}</code>" for n in names) + "</div>" for lvl, names in by.items())
    return f'<details class="levels"><summary>{head}</summary>{rows}</details>'


INLINE_CODE = re.compile(r"(`+)(.+?)\1", re.S)


def inline(text: str, page: Page | None = None) -> str:
    """Inline markdown: code, links, bold, italic. Returns HTML."""
    stash: list[str] = []

    def keep(h: str) -> str:
        stash.append(h)
        return f"\x00{len(stash) - 1}\x00"

    def code(m):
        c = m.group(2)
        if c.startswith(" ") and c.endswith(" ") and c.strip():
            c = c[1:-1]
        return keep(f"<code>{esc(c)}</code>")
    text = INLINE_CODE.sub(code, text)
    # raw inline html we allow: <kbd>, <br>, <abbr>, <dfn>
    text = re.sub(r"</?(?:kbd|br|abbr|dfn|sup|sub|small)\b[^>]*>", lambda m: keep(m.group(0)), text)
    text = esc(text)

    def link(m):
        label, url = m.group(1), m.group(2)
        if page is not None:
            page.links.append(url)
        ext = url.startswith("http")
        attrs = ' class="ext"' if ext else ""
        return keep(f'<a href="{html.escape(url)}"{attrs}>{inline_rest(label)}</a>')
    text = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", link, text)
    text = re.sub(r"&lt;(https?://[^\s&]+)&gt;", lambda m: keep(f'<a class="ext" href="{m.group(1)}">{m.group(1)}</a>'), text)
    text = inline_rest(text)
    while "\x00" in text:
        text = re.sub(r"\x00(\d+)\x00", lambda m: stash[int(m.group(1))], text)
    return text


def inline_rest(text: str) -> str:
    text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text)
    text = re.sub(r"(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*(?![\w*])", r"<em>\1</em>", text)
    text = text.replace(" -- ", " – ")
    return text


class Markdown:
    def __init__(self, ctx: Ctx, page: Page, base_dir: Path | None = None):
        self.ctx = ctx
        self.page = page
        self.base_dir = base_dir

    def heading_id(self, text: str, explicit: str | None) -> str:
        base = explicit or slugify(text)
        hid, n = base, 2
        while hid in self.page.ids:
            hid = f"{base}-{n}"; n += 1
        self.page.ids.add(hid)
        return hid

    def convert(self, src: str, toc: bool = True, shift: int = 0) -> str:
        lines = src.replace("\t", "    ").split("\n")
        return self.blocks(lines, toc, shift)

    def blocks(self, lines: list[str], toc: bool = True, shift: int = 0) -> str:
        out: list[str] = []
        i = 0
        n = len(lines)
        while i < n:
            line = lines[i]
            s = line.strip()
            if not s:
                i += 1; continue
            # fenced code
            m = re.match(r"^(\s*)(```+|~~~+)\s*([\w+-]*)\s*(.*)$", line)
            if m:
                fence, lang, info = m.group(2), m.group(3).lower(), m.group(4)
                ind = len(m.group(1))
                j = i + 1
                body = []
                while j < n and not lines[j].strip().startswith(fence):
                    body.append(lines[j][ind:] if lines[j][:ind].strip() == "" else lines[j])
                    j += 1
                i = j + 1
                if lang in ("fastc", "fc") and "fragment" not in info:
                    self.ctx.failures.append(
                        f"{self.page.id}: a ```fastc fence; put the program in website/docs/examples/ and use @example")
                out.append(code_window("\n".join(body), lang or "text", title=info if info and info != "fragment" else ""))
                continue
            # headings
            m = re.match(r"^(#{1,6})\s+(.*?)\s*(?:\{#([\w-]+)\})?\s*$", line)
            if m:
                level = len(m.group(1)) + shift
                text = m.group(2)
                hid = self.heading_id(text, m.group(3))
                h = inline(text, self.page)
                if toc and level in (2, 3):
                    self.page.toc.append((level, hid, re.sub(r"<[^>]+>", "", h)))
                level = min(level, 6)
                out.append(f'<h{level} id="{hid}"><a class="anchor" href="#{hid}" aria-hidden="true" tabindex="-1">#</a>{h}</h{level}>')
                i += 1
                continue
            # directives
            if s.startswith("@"):
                out.append(self.directive(s))
                i += 1
                continue
            # callouts
            m = re.match(r"^:::(\w+)\s*(.*)$", s)
            if m:
                kind, title = m.group(1), m.group(2)
                j = i + 1
                body = []
                while j < n and lines[j].strip() != ":::":
                    body.append(lines[j]); j += 1
                i = j + 1
                inner = self.blocks(body, toc=False)
                t = f'<p class="callout-title">{inline(title, self.page)}</p>' if title else ""
                role = ' role="note"'
                out.append(f'<div class="callout {kind}"{role}>{t}{inner}</div>')
                continue
            # raw html block
            if s.startswith("<") and re.match(r"^<(div|section|nav|table|ul|ol|p|aside|details|figure)\b", s):
                j = i
                body = []
                while j < n and lines[j].strip():
                    body.append(lines[j]); j += 1
                i = j
                raw = "\n".join(body)
                for href in re.findall(r'href="([^"]+)"', raw):
                    self.page.links.append(html.unescape(href))
                out.append(raw)
                continue
            # table
            if s.startswith("|") and i + 1 < n and re.match(r"^\s*\|?\s*:?-{2,}", lines[i + 1]):
                j = i
                rows = []
                while j < n and lines[j].strip().startswith("|"):
                    rows.append(lines[j].strip()); j += 1
                i = j
                out.append(self.table(rows))
                continue
            # blockquote
            if s.startswith(">"):
                j = i
                body = []
                while j < n and lines[j].strip().startswith(">"):
                    body.append(re.sub(r"^\s*>\s?", "", lines[j])); j += 1
                i = j
                out.append("<blockquote>" + self.blocks(body, toc=False) + "</blockquote>")
                continue
            # lists
            if re.match(r"^\s*(?:[-*+]|\d+[.)])\s+", line):
                j, h = self.list_block(lines, i)
                out.append(h)
                i = j
                continue
            # paragraph
            j = i
            para = []
            while j < n and lines[j].strip() and not self._starts_block(lines, j):
                para.append(lines[j].strip()); j += 1
            if not para:
                para.append(lines[j].strip()); j += 1
            i = j
            out.append("<p>" + inline(" ".join(para), self.page) + "</p>")
        return "\n".join(out)

    def _starts_block(self, lines, j) -> bool:
        s = lines[j].strip()
        return bool(re.match(r"^(#{1,6}\s|```|~~~|:::|@[a-z]|\|)", s)) or bool(
            re.match(r"^\s*(?:[-*+]|\d+[.)])\s+", lines[j]))

    def list_block(self, lines: list[str], i: int) -> tuple[int, str]:
        first = re.match(r"^(\s*)([-*+]|\d+[.)])\s+", lines[i])
        base = len(first.group(1))
        ordered = first.group(2)[0].isdigit()
        start_num = int(re.match(r"\d+", first.group(2)).group(0)) if ordered else 1
        items: list[list[str]] = []
        n = len(lines)
        j = i
        while j < n:
            line = lines[j]
            if not line.strip():
                # blank: continue the list only if the next non-blank line is
                # indented deeper or is another item at this level
                k = j + 1
                while k < n and not lines[k].strip():
                    k += 1
                if k < n and (len(lines[k]) - len(lines[k].lstrip()) > base or
                              re.match(r"^\s{%d}(?:[-*+]|\d+[.)])\s+" % base, lines[k])):
                    if items:
                        items[-1].append("")
                    j = k
                    continue
                break
            ind = len(line) - len(line.lstrip())
            m = re.match(r"^(\s*)([-*+]|\d+[.)])\s+(.*)$", line)
            if m and ind == base and (m.group(2)[0].isdigit()) == ordered:
                items.append([m.group(3)])
                j += 1
                continue
            if ind > base or (items and not m and ind >= base and not self._starts_block(lines, j)):
                if not items:
                    break
                items[-1].append(line)
                j += 1
                continue
            break
        parts = []
        for it in items:
            head = it[0]
            rest = it[1:]
            # dedent the continuation lines by their common indent
            nonblank = [l for l in rest if l.strip()]
            if nonblank:
                d = min(len(l) - len(l.lstrip()) for l in nonblank)
                rest = [l[d:] if l.strip() else "" for l in rest]
            # lazy continuation lines (plain text) join the first paragraph
            para = [head]
            k = 0
            while k < len(rest) and rest[k].strip() and not re.match(r"^(?:[-*+]|\d+[.)])\s+|^```|^:::|^\|", rest[k].strip()):
                para.append(rest[k].strip()); k += 1
            inner = inline(" ".join(para), self.page)
            more = rest[k:]
            if any(l.strip() for l in more):
                inner += self.blocks(more, toc=False)
            parts.append(f"<li>{inner}</li>")
        tag = "ol" if ordered else "ul"
        st = f' start="{start_num}"' if ordered and start_num != 1 else ""
        return j, f"<{tag}{st}>" + "".join(parts) + f"</{tag}>"

    def table(self, rows: list[str]) -> str:
        def cells(r):
            r = r.strip()
            if r.startswith("|"): r = r[1:]
            if r.endswith("|") and not r.endswith("\\|"): r = r[:-1]
            # split on | not inside backticks
            out, buf, tick = [], "", False
            for ch in r:
                if ch == "`": tick = not tick
                if ch == "|" and not tick:
                    out.append(buf); buf = ""
                else:
                    buf += ch
            out.append(buf)
            return [c.strip().replace("\\|", "|") for c in out]
        head = cells(rows[0])
        aligns = []
        for c in cells(rows[1]):
            aligns.append("right" if c.endswith(":") and not c.startswith(":") else "center" if c.startswith(":") and c.endswith(":") else "")
        h = ['<div class="table-wrap" tabindex="0"><table><thead><tr>']
        for k, c in enumerate(head):
            a = f' style="text-align:{aligns[k]}"' if k < len(aligns) and aligns[k] else ""
            h.append(f'<th scope="col"{a}>{inline(c, self.page)}</th>')
        h.append("</tr></thead><tbody>")
        for r in rows[2:]:
            h.append("<tr>")
            for k, c in enumerate(cells(r)):
                a = f' style="text-align:{aligns[k]}"' if k < len(aligns) and aligns[k] else ""
                h.append(f"<td{a}>{inline(c, self.page)}</td>")
            h.append("</tr>")
        h.append("</tbody></table></div>")
        return "".join(h)

    # ----- directives

    def directive(self, s: str) -> str:
        parts = s[1:].split()
        name, args = parts[0], parts[1:]
        if name == "example":
            return run_example(self.ctx, self.page, args)
        if name == "file":
            rel = args[0]
            lang = args[1] if len(args) > 1 else Path(rel).suffix.lstrip(".")
            p = EXAMPLES / rel
            if not p.exists():
                self.ctx.failures.append(f"{self.page.id}: @file {rel} doesn't exist")
                return ""
            return code_window(p.read_text().rstrip("\n"), lang, title=rel.split("/", 1)[-1] if "/" in rel else rel,
                               download=f"examples/{rel}")
        if name == "status":
            return badges_for(self.ctx.caps, args)
        if name == "cmd":
            return run_cmd(self.ctx, self.page, args)
        self.ctx.failures.append(f"{self.page.id}: unknown directive @{name}")
        return ""


def code_window(code: str, lang: str, title: str = "", download: str = "", extra_head: str = "") -> str:
    lang_label = {"fastc": "Fastc", "fc": "Fastc", "sh": "Terminal", "shell": "Terminal",
                  "console": "Terminal", "text": "Text", "toml": "TOML", "json": "JSON",
                  "sql": "SQL", "c": "C", "": "Text"}.get(lang, lang.upper())
    t = esc(title) if title else lang_label
    dl = f'<a class="dl" href="{{ROOT}}{download}" download aria-label="Download {esc(title)}" title="Download {esc(title)}"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4v11M7 10.5l5 5 5-5M5 20h14"/></svg></a>' if download else ""
    body = highlight_generic(code, lang)
    return (f'<div class="code" data-lang="{esc(lang)}"><div class="code-head"><span class="code-title">{t}</span>'
            f'{extra_head}{dl}</div><pre tabindex="0"><code>{body}</code></pre></div>')


def output_window(text: str, title: str = "It prints", cls: str = "") -> str:
    return (f'<div class="code out {cls}"><div class="code-head"><span class="code-title">{esc(title)}</span></div>'
            f'<pre tabindex="0"><code>{esc(text.rstrip())}</code></pre></div>')


# -------------------------------------------------------------- examples ---

def _clean_out(text: str) -> str:
    # Cached-build notes and absolute scratch paths are not part of a program's output.
    text = text.replace(str(EXAMPLES) + "/", "")
    # A std.log line's timestamp is the moment the build ran it: shown as
    # `…`, like test durations, so a rebuild changes no page it didn't
    # change otherwise.
    text = re.sub(r'"ts":"\d{4}-\d{2}-\d{2}T[0-9:.]+Z"', '"ts":"…"', text)
    return text


def run_example(ctx: Ctx, page: Page, args: list[str]) -> str:
    rel = args[0]
    modes = args[1:] or ["run"]
    mode = modes[0]
    opts = dict(a.split("=", 1) for a in modes[1:] if "=" in a)
    flags = {a for a in modes[1:] if "=" not in a}
    path = EXAMPLES / rel
    if not path.exists():
        ctx.failures.append(f"{page.id}: example {rel} doesn't exist")
        return ""
    ctx.examples_used[rel] = page.id
    src = path.read_text()
    if src.startswith("# docs:"):
        src = src.split("\n", 1)[1]   # the page's caption, not part of the example
    # check
    p = ctx.fastc.run("check", path.name, "--json-v1", cwd=path.parent)
    try:
        res = json.loads(p.stdout)
        ok = res.get("status") == "ok"
    except Exception:
        ok = False
    expect_error = mode == "error"
    if expect_error:
        if ok:
            ctx.failures.append(f"{page.id}: {rel} was expected to fail checking, but it checks")
    elif not ok:
        ctx.failures.append(f"{page.id}: {rel} doesn't check:\n{p.stdout}{p.stderr}")
    windows = [code_window(src.rstrip("\n"), "fastc", title=Path(rel).name, download=f"examples/{rel}",
                           extra_head=f'<span class="verified" title="Checked by the docs build with fastc {VERSION}">'
                                      f'{"checked" if mode in ("check", "error") else ("tested" if mode == "test" else "checked · run")}</span>')]
    if expect_error:
        p2 = ctx.fastc.run("check", path.name, cwd=path.parent)
        windows.append(output_window(_clean_out(p2.stdout + p2.stderr), f"$ fastc check {path.name}", "err"))
    elif mode == "run" and ctx.run_examples and ok:
        argv = opts.get("args", "").split(",") if opts.get("args") else []
        env = {}
        if "env" in opts:
            k, v = opts["env"].split(":", 1)
            env[k] = v
        r = ctx.fastc.run("run", path.name, *argv, cwd=path.parent, timeout=300, env=env)
        ctx.example_runs += 1
        want = int(opts.get("exit", "0"))
        if r.returncode != want:
            ctx.failures.append(f"{page.id}: fastc run {rel} exited {r.returncode} (want {want}):\n{r.stdout}{r.stderr}")
        label = f"$ fastc run {path.name}" + (" " + " ".join(argv) if argv else "")
        if r.stdout.strip() or not r.stderr.strip():
            windows.append(output_window(_clean_out(r.stdout) or "(no output)", label))
        if r.stderr.strip() and "nostderr" not in flags:
            windows.append(output_window(_clean_out(r.stderr), "stderr" if r.stdout.strip() else label + "   (stderr)", "err"))
    elif mode == "test" and ctx.run_examples and ok:
        r = ctx.fastc.run("test", path.name, cwd=path.parent, timeout=600)
        ctx.example_runs += 1
        if r.returncode != int(opts.get("exit", "0")):
            ctx.failures.append(f"{page.id}: fastc test {rel} failed:\n{r.stdout}{r.stderr}")
        out = _clean_out(r.stdout + r.stderr)
        out = re.sub(r"\(\d+(?:\.\d+)?\s*m?s\)", "(…)", out)
        out = re.sub(r"in \d+(?:\.\d+)?\s*m?s", "in …", out)
        windows.append(output_window(out, f"$ fastc test {path.name}"))
    return '<div class="example">' + "".join(windows) + "</div>"


def run_cmd(ctx: Ctx, page: Page, args: list[str]) -> str:
    """@cmd ARGS…: run `fastc ARGS` in the examples folder and show it.
    `{ex}/path` names an example; `--cwd=dir` runs in examples/dir."""
    cwd = EXAMPLES
    shown = []
    real = []
    maxlines = 0
    pretty = False
    want_exit = 0
    for a in args:
        if a.startswith("--cwd="):
            cwd = EXAMPLES / a[6:]
            continue
        if a.startswith("--lines="):
            maxlines = int(a[8:]); continue
        if a == "--pretty":
            pretty = True; continue
        if a.startswith("--exit="):
            want_exit = int(a[7:]); continue
        real.append(a)
        shown.append(a)
    r = ctx.fastc.run(*real, cwd=cwd, timeout=300)
    if r.returncode not in (0, 1, want_exit):
        ctx.failures.append(f"{page.id}: fastc {' '.join(real)} exited {r.returncode}:\n{r.stdout}{r.stderr}")
    out = _clean_out(r.stdout + (r.stderr if r.stderr.strip() else ""))
    note = ""
    if pretty:
        try:
            out = json.dumps(json.loads(r.stdout), indent=2, ensure_ascii=False) + "\n"
            note = "   (one line of JSON, indented for this page)"
        except ValueError:
            pass
    if maxlines:
        ls = out.rstrip("\n").split("\n")
        if len(ls) > maxlines:
            out = "\n".join(ls[:maxlines]) + f"\n… ({len(ls) - maxlines} more lines)"
    cmdline = "$ fastc " + " ".join(shown)
    return ('<div class="code out term"><div class="code-head"><span class="code-title">Terminal' + esc(note) + '</span></div>'
            f'<pre tabindex="0"><code><span class="prompt">$ </span>{esc("fastc " + " ".join(shown))}\n{esc(out.rstrip())}</code></pre></div>')


# ----------------------------------------------------------- page files ---

def parse_front(text: str) -> tuple[dict, str]:
    meta = {}
    if text.startswith("---\n"):
        end = text.index("\n---\n", 4)
        for line in text[4:end].split("\n"):
            if ":" in line:
                k, v = line.split(":", 1)
                meta[k.strip()] = v.strip()
        text = text[end + 5:]
    return meta, text


def load_md_page(ctx: Ctx, pid: str, title: str) -> Page:
    path = PAGES / f"{pid}.md"
    if not path.exists():
        raise SystemExit(f"missing page source {path}")
    meta, text = parse_front(path.read_text())
    page = Page(id=pid, title=meta.get("title", title), description=meta.get("description", ""),
                source=str(path.relative_to(REPO)))
    if meta.get("status"):
        page.status = [s.strip() for s in meta["status"].split(",") if s.strip()]
    page.body = Markdown(ctx, page).convert(text)
    return page


# ---------------------------------------------------- generated: std ---

def module_header_doc(source: str, module: str) -> str:
    """The comment block at the top of std/MODULE.fc, as printed by
    `fastc docs std.MODULE --source`."""
    m = re.search(r"==> std/%s\.fc <==\n(.*?)(?:\n==> |\Z)" % re.escape(module), source, re.S)
    body = m.group(1) if m else source
    lines = []
    for line in body.split("\n"):
        if line.startswith("#"):
            lines.append(line[1:][1:] if line.startswith("# ") else line[1:])
        elif not line.strip() and not lines:
            continue
        else:
            break
    return "\n".join(lines).strip()


def doc_to_md(doc: str) -> str:
    """A std doc comment is prose with `code`; keep its paragraphs, and treat
    lines starting with `- ` as list items."""
    return doc


ADR_RE = re.compile(r"\bADR (\d{4})")


def adr_link(num: str) -> str:
    hits = sorted((REPO / "docs" / "adr").glob(f"{num}-*.md"))
    href = f"{GITHUB}/blob/main/docs/adr/{hits[0].name}" if hits else f"{GITHUB}/tree/main/docs/adr"
    return f'<a class="ext" href="{href}">ADR {num}</a>'


def strip_adr_refs(doc: str) -> str:
    """API text for readers: design-record references go to the Design
    notes line, not into every sentence."""
    doc = re.sub(r"\s*\(ADR \d{4}[^()]*\)", "", doc)
    return doc


def std_page(ctx: Ctx, module: str) -> Page:
    data = ctx.fastc.json("docs", f"std.{module}", "--json")
    src = ctx.fastc.out("docs", f"std.{module}", "--source")
    level = ctx.caps["std_modules"][module]
    level = level if isinstance(level, str) else level["status"]
    page = Page(id=f"std/{module}", title=f"std.{module}", description=STD_BLURB.get(module, ""),
                source=f"website/docs/_source/pages/std/{module}.md")
    page.status = [f"std:{module}"]
    md = Markdown(ctx, page)
    parts = []
    header = module_header_doc(src, module)
    adrs = sorted(set(ADR_RE.findall(header)) | {n for e in data["exports"] for n in ADR_RE.findall(e.get("doc") or "")})
    lead = STD_BLURB.get(module, "")
    parts.append(f'<p class="lead">{esc(lead)}.</p>')
    intro = PAGES / "std" / f"{module}.md"
    if intro.exists():
        parts.append(md.convert(intro.read_text()))
    else:
        ctx.failures.append(f"std/{module}: no introduction in website/docs/_source/pages/std/{module}.md")
    parts.append(f'<div class="import-line">{code_window(f"import std.{module}", "fastc", title="Import")}</div>')
    # the example comes first: what the module looks like in use
    sd = EXAMPLES / "std"
    exs = sorted(p.relative_to(EXAMPLES).as_posix() for p in list(sd.glob(f"{module}.fc")) + list(sd.glob(f"{module}_*.fc")))
    exs += STD_EXTRA_EXAMPLES.get(module, [])
    if exs:
        title = "Example" if len(exs) == 1 else "Examples"
        hid = md.heading_id(title, "example")
        page.toc.append((2, hid, title))
        parts.append(f'<h2 id="{hid}"><a class="anchor" href="#{hid}" aria-hidden="true" tabindex="-1">#</a>{title}</h2>')
        for rel in exs:
            first = (EXAMPLES / rel).read_text().split("\n", 1)[0]
            mode = "run"
            m = re.match(r"#\s*docs:\s*(.*)$", first)
            caption = ""
            if m:
                bits = m.group(1).split("|")
                mode = bits[0].strip() or "run"
                caption = bits[1].strip() if len(bits) > 1 else ""
            if caption:
                parts.append(f"<p>{inline(caption)}</p>")
            parts.append(run_example(ctx, page, [rel] + mode.split()))
    else:
        ctx.failures.append(f"std/{module}: no example in website/docs/examples/std/{module}.fc")
    exports = data["exports"]
    extra = STD_DESCRIPTIONS.get(module, {})
    types = [e for e in exports if e["kind"] == "type"]
    fns = [e for e in exports if e["kind"] != "type"]

    def grouped(items):
        order, groups = [], {}
        for e in items:
            if e["name"] not in groups:
                order.append(e["name"]); groups[e["name"]] = []
            groups[e["name"]].append(e)
        return [(nm, groups[nm]) for nm in order]

    def docs_of(nm, group):
        docs = []
        for e in group:
            d = strip_adr_refs(e.get("doc") or "")
            if d and d not in docs:
                docs.append(d)
        if docs:
            return docs, False
        if nm in extra:
            return [extra[nm]], True
        ctx.failures.append(f"std/{module}: `{nm}` has no doc comment and no line in std-descriptions.json")
        return [], False

    hid = md.heading_id("Summary", "summary")
    page.toc.append((2, hid, "Summary"))
    parts.append(f'<h2 id="{hid}"><a class="anchor" href="#{hid}" aria-hidden="true" tabindex="-1">#</a>Summary</h2>')
    parts.append(f'<p>{len(grouped(types))} type{"s" if len(grouped(types)) != 1 else ""} and {len(grouped(fns))} function{"s" if len(grouped(fns)) != 1 else ""}. '
                 f'Every export has the module\'s level: {status_badge(level, True)}.</p>')
    rows = []
    for nm, group in grouped(types) + grouped(fns):
        e = group[0]
        anchor = f"{e['kind']}-{nm}"
        docs, _ = docs_of(nm, group)
        first = re.split(r"(?<=[a-z0-9`)])\. ", docs[0].split("\n\n")[0].replace("\n", " "))[0] if docs else ""
        if first and not first.endswith("."):
            first += "."
        rows.append(f'<tr><td><a href="#{anchor}"><code>{esc(nm)}</code></a>{" <small>×%d</small>" % len(group) if len(group) > 1 else ""}</td>'
                    f'<td>{e["kind"]}</td><td>{inline(first)}</td></tr>')
    parts.append('<div class="table-wrap" tabindex="0"><table class="api-summary"><thead><tr><th scope="col">Name</th><th scope="col">Kind</th><th scope="col">Description</th></tr></thead><tbody>'
                 + "".join(rows) + "</tbody></table></div>")
    for title, items in (("Types", types), ("Functions", fns)):
        if not items:
            continue
        hid = md.heading_id(title, title.lower())
        page.toc.append((2, hid, title))
        parts.append(f'<h2 id="{hid}"><a class="anchor" href="#{hid}" aria-hidden="true" tabindex="-1">#</a>{title}</h2>')
        for nm, group in grouped(items):
            anchor = f"{group[0]['kind']}-{nm}"
            page.ids.add(anchor)
            page.toc.append((3, anchor, nm))
            sigs = "\n".join(e["signature"] for e in group)
            docs, written = docs_of(nm, group)
            doc_html = "".join('<div class="api-doc">' + Markdown(ctx, page).convert(d, toc=False, shift=3) + "</div>" for d in docs)
            if written:
                doc_html += '<p class="api-note">Described for these docs: the shipped source has no doc comment here.</p>'
            parts.append(
                f'<section class="api" id="{anchor}" aria-labelledby="{anchor}-h"><div class="api-head">'
                f'<h3 id="{anchor}-h"><a class="anchor" href="#{anchor}" aria-hidden="true" tabindex="-1">#</a><code>{esc(nm)}</code></h3>'
                f'<span class="api-kind">{group[0]["kind"]}{" · %d overloads" % len(group) if len(group) > 1 else ""}</span>{status_badge(level, True)}</div>'
                f'<pre class="sig" tabindex="0"><code>{highlight_fastc(sigs)}</code></pre>{doc_html}</section>')
            page.search.append({"t": f"std.{module}.{nm}", "h": group[0]["signature"], "a": anchor,
                                "x": " ".join(docs)[:240], "k": "api"})
    notes = [f'<a class="ext" href="{GITHUB}/blob/main/std/{module}.fc">std/{module}.fc</a> (or <code>fastc docs std.{module} --source</code>)']
    if adrs:
        notes.append("design records " + ", ".join(adr_link(n) for n in adrs))
    parts.append(f'<p class="design-notes"><b>Design notes:</b> the API above is generated from <code>fastc docs std.{module} --json</code>. Source: {"; ".join(notes)}.</p>')
    # more
    guide = STD_GUIDES.get(module)
    if guide:
        parts.append(f'<div class="callout tip" role="note"><p class="callout-title">Guide</p><p>{guide}</p></div>')
    page.body = "\n".join(parts)
    return page


# Examples kept elsewhere (a project folder) that a std page shows too.
STD_DESCRIPTIONS = {k: v for k, v in json.loads((HERE / "std-descriptions.json").read_text()).items() if not k.startswith("_")}
STD_EXTRA_EXAMPLES = {"postgres": ["pg/main.fc"]}

STD_GUIDES = {
    "http": 'Walk through a whole API in <a href="{ROOT}guides/http.html">HTTP servers and route tests</a>.',
    "json": 'See <a href="{ROOT}guides/json.html">Working with JSON</a> and <a href="{ROOT}language/type-clauses.html">JSON views</a>.',
    "sqlite": 'See <a href="{ROOT}guides/databases.html">Databases</a> and <a href="{ROOT}language/sql.html">SQL and databases</a>.',
    "postgres": 'See <a href="{ROOT}guides/databases.html#postgresql">Databases: PostgreSQL</a>.',
    "sql": 'See <a href="{ROOT}language/sql.html">SQL and databases</a>.',
    "process": 'See <a href="{ROOT}guides/cli.html">Command-line tools</a>.',
    "fs": 'See <a href="{ROOT}guides/files.html">Files and the environment</a>.',
    "log": 'See <a href="{ROOT}guides/logging.html">Logging and secrets</a>.',
    "par": 'See <a href="{ROOT}guides/parallelism.html">Parallel loops with std.par</a>.',
    "memory": 'See <a href="{ROOT}language/systems.html">Blocks, layouts and bytes</a>.',
    "auth": 'See <a href="{ROOT}guides/auth.html">Passwords and signed tokens</a>.',
    "crypto": 'See <a href="{ROOT}guides/auth.html">Passwords and signed tokens</a>.',
    "secret": 'See <a href="{ROOT}guides/logging.html#secrets">Logging and secrets</a>.',
    "html": 'See <a href="{ROOT}language/views.html">Declarative views</a>.',
}


def std_index(ctx: Ctx) -> Page:
    page = Page(id="std/index", title="Standard library", source="std/README.md", source_kind="view",
                description="Every module shipped inside the compiler, with its level.")
    rows = []
    for m in STD_MODULES_ORDER:
        lvl = ctx.caps["std_modules"][m]
        lvl = lvl if isinstance(lvl, str) else lvl["status"]
        n = len(ctx.fastc.json("docs", f"std.{m}", "--json")["exports"])
        rows.append(f'<a class="mod-card" href="{m}.html"><span class="mod-name"><code>std.{m}</code>{status_badge(lvl, True)}</span>'
                    f'<span class="mod-blurb">{esc(STD_BLURB[m])}</span><span class="mod-count">{n} exports</span></a>')
    md = Markdown(ctx, page)
    intro = md.convert((PAGES / "std" / "index.md").read_text())
    page.body = intro + '<div class="mod-grid">' + "".join(rows) + "</div>"
    page.source = str((PAGES / "std" / "index.md").relative_to(REPO))
    page.source_kind = "edit"
    return page


def builtin_page(ctx: Ctx, recv: str) -> Page:
    query = "[int]" if recv == "array" else recv
    data = ctx.fastc.json("docs", query, "--json", "--signatures")
    plain = ctx.fastc.json("docs", query, "--json")
    title = {"array": "Arrays", "map": "Maps", "Block": "Block[T]"}.get(recv, recv)
    page = Page(id=f"builtins/{recv.lower()}", title=title, source=f"website/docs/_source/pages/builtins/{recv.lower()}.md")
    md = Markdown(ctx, page)
    intro_path = PAGES / "builtins" / f"{recv.lower()}.md"
    parts = []
    if intro_path.exists():
        meta, text = parse_front(intro_path.read_text())
        page.description = meta.get("description", "")
        if meta.get("status"):
            page.status = [s.strip() for s in meta["status"].split(",")]
        parts.append(md.convert(text))
    hid = md.heading_id("Methods", "methods")
    page.toc.append((2, hid, "Methods"))
    receiver = data.get("receiver", recv)
    cov = data.get("coverage", "")
    parts.append(f'<h2 id="{hid}"><a class="anchor" href="#{hid}" aria-hidden="true" tabindex="-1">#</a>Methods</h2>')
    parts.append(f'<p>From <code>fastc docs {esc(query)} --json --signatures</code> (receiver <code>{esc(receiver)}</code>'
                 + (f', coverage <code>{esc(cov)}</code>' if cov else "") + ').'
                 + (' The compiler says this list is a subset: it is not every method the type has.' if "subset" in cov else "")
                 + "</p>")
    rows = []
    for mth in data["methods"]:
        params = mth.get("parameters", "")
        ret = mth.get("returns", "")
        sig = f"{mth['name']}({params}) -> {ret}" if ret else f"{mth['name']}({params})"
        notes = []
        if mth.get("mutable"):
            notes.append("needs a <code>mut</code> receiver")
        if mth.get("constraints"):
            notes.append(f"requires <code>{esc(mth['constraints'])}</code>")
        anchor = f"m-{mth['name']}"
        if anchor in page.ids:
            anchor = f"{anchor}-{len(page.ids)}"
        page.ids.add(anchor)
        rows.append(f'<tr id="{anchor}"><td><code class="hl">{highlight_fastc(sig)}</code></td><td><code>{esc(mth.get("example", ""))}</code></td><td>{"; ".join(notes)}</td></tr>')
        page.search.append({"t": f"{receiver}.{mth['name']}", "h": sig, "a": anchor, "x": mth.get("example", ""), "k": "api"})
    parts.append('<div class="table-wrap" tabindex="0"><table class="api-summary"><thead><tr><th scope="col">Signature</th><th scope="col">Example</th><th scope="col">Notes</th></tr></thead><tbody>'
                 + "".join(rows) + "</tbody></table></div>")
    if recv == "array":
        base = {m["name"] for m in data["methods"]}
        for other in ("[float]", "[str]", "[byte]"):
            od = ctx.fastc.json("docs", other, "--json", "--signatures")
            extra = [m for m in od["methods"] if m["name"] not in base]
            if not extra:
                continue
            ohid = md.heading_id(f"Only on {other}", None)
            page.toc.append((3, ohid, f"Only on {other}"))
            parts.append(f'<h3 id="{ohid}"><a class="anchor" href="#{ohid}" aria-hidden="true" tabindex="-1">#</a>Only on <code>{esc(other)}</code></h3>')
            parts.append(f'<p>Methods <code>fastc docs {esc(other)} --json --signatures</code> lists beyond those of <code>[int]</code>.</p>')
            orows = []
            for mth in extra:
                sig = f"{mth['name']}({mth.get('parameters', '')}) -> {mth.get('returns', '')}"
                anchor = f"m-{mth['name']}"
                if anchor in page.ids:
                    anchor = f"{anchor}-{slugify(other)}"
                page.ids.add(anchor)
                orows.append(f'<tr id="{anchor}"><td><code class="hl">{highlight_fastc(sig)}</code></td><td><code>{esc(mth.get("example", ""))}</code></td><td>{"needs a <code>mut</code> receiver" if mth.get("mutable") else ""}</td></tr>')
                page.search.append({"t": f"{other}.{mth['name']}", "h": sig, "a": anchor, "x": mth.get("example", ""), "k": "api"})
            parts.append('<div class="table-wrap" tabindex="0"><table class="api-summary"><thead><tr><th scope="col">Signature</th><th scope="col">Example</th><th scope="col">Notes</th></tr></thead><tbody>' + "".join(orows) + "</tbody></table></div>")
    names = plain.get("methods") or []
    if names and isinstance(names[0], str) and len(names) != len(data["methods"]):
        extra = sorted(set(names) - {m["name"] for m in data["methods"]})
        if extra:
            parts.append("<p>Names <code>fastc docs " + esc(recv) + " --json</code> lists without a signature: "
                         + ", ".join(f"<code>{esc(x)}</code>" for x in extra) + ".</p>")
    page.body = "\n".join(parts)
    return page


# -------------------------------------------------- generated: other ---

def cli_page(ctx: Ctx) -> Page:
    page = Page(id="tools/cli", title="Command reference", source="website/docs/_source/pages/tools/cli.md")
    meta, text = parse_front((PAGES / "tools" / "cli.md").read_text())
    page.description = meta.get("description", "")
    md = Markdown(ctx, page)
    parts = [md.convert(text)]
    helptext = ctx.fastc.out("--help")
    hid = md.heading_id("Every command", "every-command")
    page.toc.append((2, hid, "Every command"))
    parts.append(f'<h2 id="{hid}"><a class="anchor" href="#{hid}" aria-hidden="true" tabindex="-1">#</a>Every command</h2>')
    parts.append("<p>Each row is a line of <code>fastc --help</code>; the level comes from <code>fastc capabilities --json</code>, and the arguments from its <code>args</code>.</p>")
    cmds = ctx.caps["commands"]
    usage = {}
    for line in helptext.split("\n"):
        m = re.match(r"^  fastc ([a-z-]+)(.*)$", line)
        if m:
            usage.setdefault(m.group(1), []).append(line.strip())
    order = ["run", "build", "check", "test", "fmt", "new", "add", "sync", "verify", "explain", "explain-c",
             "db", "symbols", "docs", "examples", "agent", "capabilities", "check-buffer", "doctor", "version",
             "lsp", "ui", "run-modules", "check-modules", "explain-modules", "build-modules", "export-classifier"]
    for c in order + [c for c in cmds if c not in order]:
        if c not in cmds:
            continue
        info = cmds[c]
        lvl = info["status"]
        aid = f"cmd-{c}"
        page.ids.add(aid)
        page.toc.append((3, aid, c))
        args = info.get("args", [])
        arg_html = "".join(f"<li><code>{esc(a)}</code></li>" if len(a) < 40 and " " not in a.strip() else f"<li>{inline(a)}</li>" for a in args) or "<li>none</li>"
        u = "\n".join("$ " + x for x in usage.get(c, []))
        uw = code_window(u, "sh", title="fastc --help") if u else ""
        scope = f'<p class="scope"><b>Scope:</b> {inline(info["scope"])}</p>' if info.get("scope") else ""
        parts.append(f'<section class="api" id="{aid}" aria-labelledby="{aid}-h"><div class="api-head"><h3 id="{aid}-h"><a class="anchor" href="#{aid}" aria-hidden="true" tabindex="-1">#</a><code>fastc {esc(c)}</code></h3>{status_badge(lvl, True)}</div>'
                     f'{uw}<p class="args-label">Arguments</p><ul class="args">{arg_html}</ul>{scope}</section>')
        page.search.append({"t": f"fastc {c}", "h": (usage.get(c) or [""])[0], "a": aid, "x": " ".join(args)[:240], "k": "cmd"})
    hid = md.heading_id("Full help text", "full-help")
    page.toc.append((2, hid, "Full help text"))
    parts.append(f'<h2 id="{hid}"><a class="anchor" href="#{hid}" aria-hidden="true" tabindex="-1">#</a>Full help text</h2>')
    parts.append(output_window(helptext, "$ fastc --help"))
    page.body = "\n".join(parts)
    return page


def status_page(ctx: Ctx) -> Page:
    page = Page(id="reference/status", title="Feature status", source="website/docs/_source/pages/reference/status.md")
    meta, text = parse_front((PAGES / "reference" / "status.md").read_text())
    page.description = meta.get("description", "")
    md = Markdown(ctx, page)
    parts = [md.convert(text)]
    caps = ctx.caps
    counts = {}
    for k, v in caps["features"].items():
        counts[v] = counts.get(v, 0) + 1
    summary = " · ".join(f"{status_badge(l, True)} {n}" for l, n in sorted(counts.items(), key=lambda x: ["stable", "supported", "experimental", "in_progress", "not_available"].index(x[0])))
    parts.append(f'<p class="count-line">{len(caps["features"])} language features: {summary}</p>')
    for title, key, aid in (("Language features", "features", "features"), ("Standard library modules", "std_modules", "std-modules"), ("Commands", "commands", "commands")):
        hid = md.heading_id(title, aid)
        page.toc.append((2, hid, title))
        parts.append(f'<h2 id="{hid}"><a class="anchor" href="#{hid}" aria-hidden="true" tabindex="-1">#</a>{title}</h2>')
        rows = []
        for name, v in caps[key].items():
            lvl = v if isinstance(v, str) else v["status"]
            where = FEATURE_PAGES.get(name) if key == "features" else (STD_ELSEWHERE.get(name, f"{{ROOT}}std/{name}.html") if key == "std_modules" else f"{{ROOT}}tools/cli.html#cmd-{name}")
            link = f'<a href="{where}">{esc(name)}</a>' if where else esc(name)
            rows.append(f'<tr data-level="{lvl}"><td><code>{link}</code></td><td>{status_badge(lvl, True)}</td></tr>')
        parts.append(f'<div class="table-wrap" tabindex="0"><table class="status-table" data-filterable><thead><tr><th scope="col">Name</th><th scope="col">Level</th></tr></thead><tbody>{"".join(rows)}</tbody></table></div>')
    hid = md.heading_id("Status levels", "levels")
    page.toc.append((2, hid, "Status levels"))
    parts.append(f'<h2 id="{hid}"><a class="anchor" href="#{hid}" aria-hidden="true" tabindex="-1">#</a>Status levels</h2>')
    rows = "".join(f"<tr><td>{status_badge(k, True) if k in STATUS_LABEL else '<code>' + esc(k) + '</code>'}</td><td><code>{esc(k)}</code></td><td>{inline(v)}</td></tr>" for k, v in caps["status_levels"].items())
    parts.append(f'<div class="table-wrap" tabindex="0"><table><thead><tr><th scope="col">Badge</th><th scope="col">Value in the schema</th><th scope="col">Meaning</th></tr></thead><tbody>{rows}</tbody></table></div>')
    page.body = "\n".join(parts)
    return page


# feature key -> page that documents it (filled from page front matter)
FEATURE_PAGES: dict[str, str] = {}


def parse_changelog() -> list[tuple[str, str, str]]:
    text = (REPO / "CHANGELOG.md").read_text()
    out = []
    for m in re.finditer(r"^## (\S+)(?: — (\S+))?\n(.*?)(?=^## |\Z)", text, re.S | re.M):
        out.append((m.group(1), m.group(2) or "", m.group(3).strip()))
    return out


def release_pages(ctx: Ctx, entries) -> list[Page]:
    pages = []
    released = [(v, d, b) for v, d, b in entries if v != "Unreleased"]
    idx = Page(id="reference/releases/index", title="Release notes", source="CHANGELOG.md", source_kind="view",
               description="Every release, newest first, from CHANGELOG.md.")
    cards = []
    for v, d, b in released:
        heads = re.findall(r"^### (.*)$", b, re.M)
        lis = "".join(f"<li>{inline(h)}</li>" for h in heads[:6]) + (f"<li class=\"muted\">and {len(heads) - 6} more sections</li>" if len(heads) > 6 else "")
        cards.append(f'<article class="rel-card"><h2 id="v{v.replace(".", "-")}"><a href="{v}.html">{v}</a> <span class="date">{d}</span>'
                     f'{"<span class=\"badge preview sm\">current</span>" if v == VERSION else ""}</h2><ul>{lis}</ul></article>')
        idx.ids.add(f"v{v.replace('.', '-')}")
        idx.toc.append((2, f"v{v.replace('.', '-')}", v))
    unreleased = [b for v, d, b in entries if v == "Unreleased"]
    note = ('<div class="callout note" role="note"><p class="callout-title">Unreleased</p><p>CHANGELOG.md also has an Unreleased section: '
            f'fixes on <code>main</code> after {VERSION}. They aren\'t part of any release yet; read them in <a class="ext" href="{GITHUB}/blob/main/CHANGELOG.md#unreleased">CHANGELOG.md</a>.</p></div>') if unreleased else ""
    idx.body = (f'<p class="lead">Each release, newest first. The text is CHANGELOG.md\'s, converted for the web; '
                f'<a href="{{ROOT}}../../versions.html">the versions page</a> tells the same story in plainer words, with examples.</p>' + note + "".join(cards))
    pages.append(idx)
    for v, d, b in released:
        p = Page(id=f"reference/releases/{v}", title=f"Fastc {v}", source="CHANGELOG.md", source_kind="view",
                 description=f"Released {d}. From CHANGELOG.md.")
        md = Markdown(ctx, p)
        # CHANGELOG's ### become h2 here
        body = re.sub(r"^### ", "## ", b, flags=re.M)
        body = re.sub(r"^#### ", "### ", body, flags=re.M)
        # Code fences in the changelog are history, not examples: mark them as fragments.
        body = re.sub(r"^(\s*```)(fastc|fc)\s*$", r"\1\2 fragment", body, flags=re.M)
        # Links in CHANGELOG.md are relative to the repository: send them to GitHub.
        body = re.sub(r"\]\((?!https?:|#|mailto:)([^)\s]+)\)", lambda m: f"]({GITHUB}/blob/main/{m.group(1).lstrip('./')})", body)
        html_body = md.convert(body)
        p.body = (f'<p class="lead">Released {d}. {"This is the version these docs describe." if v == VERSION else "An older release: these docs describe " + VERSION + "."}</p>'
                  f'<p class="rel-links"><a class="ext" href="{GITHUB}/releases/tag/v{v}">Release on GitHub</a> · '
                  f'<a href="{{ROOT}}../../versions.html#v{v.replace(".", "-")}">Plain-words summary</a></p>' + html_body)
        pages.append(p)
    return pages


def recipes_page(ctx: Ctx) -> Page:
    page = Page(id="guides/recipes", title="Recipe catalog", source="website/docs/_source/pages/guides/recipes.md")
    meta, text = parse_front((PAGES / "guides" / "recipes.md").read_text())
    page.description = meta.get("description", "")
    md = Markdown(ctx, page)
    parts = [md.convert(text)]
    data = ctx.fastc.json("agent", "recipes", "--json")
    catalog = ctx.fastc.out("agent", "recipes")
    expected = {}
    for line in catalog.split("\n"):
        m = re.match(r"^\| (\w+) \| (.*) \|$", line)
        if m and m.group(1) != "Name":
            cells = [c.strip() for c in m.group(2).split(" | ")]
            expected[m.group(1)] = cells
    tmp = HERE / ".recipes"
    shutil.rmtree(tmp, ignore_errors=True)
    tmp.mkdir()
    for r in data["recipes"]:
        name = r["name"]
        src = ctx.fastc.out("agent", "recipe", name)
        f = tmp / f"{name}.fc"
        f.write_text(src)
        p = ctx.fastc.run("check", f.name, "--json-v1", cwd=tmp)
        ok = '"status":"ok"' in p.stdout
        if not ok:
            ctx.failures.append(f"recipe {name} doesn't check: {p.stdout}")
        aid = f"recipe-{name}"
        page.ids.add(aid)
        page.toc.append((3, aid, name))
        exp = expected.get(name, [])
        desc = " — ".join(inline(c) for c in exp)
        parts.append(f'<section class="api" id="{aid}" aria-labelledby="{aid}-h"><div class="api-head"><h3 id="{aid}-h"><a class="anchor" href="#{aid}" aria-hidden="true" tabindex="-1">#</a><code>{esc(name)}</code></h3>'
                     f'<span class="api-kind">{r["source_bytes"]} bytes · {esc(r.get("validation", ""))}</span></div>'
                     + (f"<p>{desc}</p>" if desc else "")
                     + f'<details class="recipe-src"><summary>Source: <code>fastc agent recipe {esc(name)}</code></summary>'
                     + code_window(src.rstrip("\n"), "fastc", title=f"{name}.fc", extra_head='<span class="verified">checked</span>')
                     + "</details></section>")
        page.search.append({"t": f"recipe {name}", "h": " ".join(exp)[:120], "a": aid, "x": src[:200], "k": "recipe"})
    shutil.rmtree(tmp, ignore_errors=True)
    page.body = "\n".join(parts)
    return page


# --------------------------------------------------------------- layout ---

VERSION = ""
# The folder and the name shown: `v0.2.12` and `0.2.12` for a release's
# docs, `next` and `main (unreleased)` with --next, which builds what main
# has now, beside the release's docs and without changing them.
DIR = ""
SHOWN = ""
NEXT = False


def rel_root(pid: str) -> str:
    depth = pid.count("/")
    return "../" * depth


def page_url(pid: str) -> str:
    return pid + ".html"


ICONS = """<svg width="0" height="0" style="position:absolute" aria-hidden="true"><defs>
<symbol id="i-search" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></symbol>
<symbol id="i-sun" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></symbol>
<symbol id="i-moon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z"/></symbol>
<symbol id="i-auto" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><circle cx="12" cy="12" r="8.5"/><path d="M12 3.5v17A8.5 8.5 0 0 0 12 3.5z" fill="currentColor"/></symbol>
<symbol id="i-menu" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 7h16M4 12h16M4 17h16"/></symbol>
<symbol id="i-x" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M6 6l12 12M18 6L6 18"/></symbol>
<symbol id="i-copy" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h8"/></symbol>
<symbol id="i-check" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12.5l4.5 4.5L19 7.5"/></symbol>
<symbol id="i-chev" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 9l6 6 6-6"/></symbol>
<symbol id="i-left" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 6l-6 6 6 6"/></symbol>
<symbol id="i-right" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 6l6 6-6 6"/></symbol>
<symbol id="i-edit" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 20h4L19 9l-4-4L4 16z"/><path d="M13.5 6.5l4 4"/></symbol>
<symbol id="i-github" viewBox="0 0 24 24" fill="currentColor"><path d="M12 2a10 10 0 0 0-3.2 19.5c.5.1.7-.2.7-.5v-1.7c-2.8.6-3.4-1.3-3.4-1.3-.4-1.2-1.1-1.5-1.1-1.5-.9-.6.1-.6.1-.6 1 .1 1.5 1 1.5 1 .9 1.5 2.4 1.1 2.9.8.1-.7.4-1.1.6-1.3-2.2-.3-4.6-1.1-4.6-5 0-1.1.4-2 1-2.7-.1-.3-.4-1.3.1-2.7 0 0 .8-.3 2.8 1a9.6 9.6 0 0 1 5 0c1.9-1.3 2.8-1 2.8-1 .5 1.4.2 2.4.1 2.7.6.7 1 1.6 1 2.7 0 3.9-2.4 4.7-4.6 5 .4.3.7.9.7 1.9V21c0 .3.2.6.7.5A10 10 0 0 0 12 2z"/></symbol>
</defs></svg>"""

FAVICON = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Crect width='16' height='16' rx='3.5' fill='%230047ab'/%3E%3Cpath fill='%23fff' d='M3 3h4v2H3zM9 3h4v2H9zM9 5h2v2H9zM7 7h2v2H7zM5 9h2v2H5zM3 11h4v2H3zM9 11h4v2H9z'/%3E%3Cpath fill='%237fb0ff' d='M7 3h2v2H7zM7 11h2v2H7z'/%3E%3C/svg%3E"


MENU_BUTTON = '<button class="icon-btn side-btn" type="button" aria-controls="sidebar" aria-expanded="false" aria-label="Open navigation"><svg aria-hidden="true"><use href="#i-menu"/></svg></button>'
CURRENT = ' aria-current="page"'
CURRENT_AREA = ' aria-current="true"'


def area_page(area, nav) -> str:
    """The first page of an area; the docs' front page has no area of its own."""
    return next(pid for pid, _ in nav[area[2][0]] if pid != "index")


def render(page: Page, flat: list[tuple[str, str, str]], versions: list[dict]) -> str:
    root = rel_root(page.id)
    sect = next(s for pid, _, s in flat if pid == page.id)
    here = area_of(sect)
    front = page.id == "index"
    nav = dict(NAV)

    def links(items) -> str:
        return "".join(f'<li><a href="{root}{page_url(pid)}"{CURRENT if pid == page.id else ""}>{esc(title)}</a></li>'
                       for pid, title in items)

    # sidebar: the sections of this page's area
    nav_html = [f'<div class="nav-sect"><p>{esc(s)}</p><ul>{links(nav[s])}</ul></div>' for s in here[2]]
    tabs = "".join(f'<li><a href="{root}{page_url(area_page(a, nav))}"{CURRENT_AREA if a is here and not front else ""}>{a[0]}</a></li>' for a in AREAS)
    directory = "".join(
        f'<div class="dir-row"><div><h3>{a[0]}</h3><p>{a[1]}</p></div><ul>'
        + links([x for s in a[2] for x in nav[s] if x[0] != "index"]) + "</ul></div>" for a in AREAS)
    # prev / next
    idx = next(i for i, (pid, _, _) in enumerate(flat) if pid == page.id)
    prev_ = flat[idx - 1] if idx > 0 else None
    next_ = flat[idx + 1] if idx + 1 < len(flat) else None
    pn = '<nav class="pager" aria-label="Previous and next pages">'
    if prev_:
        pn += f'<a class="prev" href="{root}{page_url(prev_[0])}" rel="prev"><span class="dir"><svg aria-hidden="true"><use href="#i-left"/></svg>Previous</span><span class="t">{esc(prev_[1])}</span></a>'
    else:
        pn += "<span></span>"
    if next_:
        pn += f'<a class="next" href="{root}{page_url(next_[0])}" rel="next"><span class="dir">Next<svg aria-hidden="true"><use href="#i-right"/></svg></span><span class="t">{esc(next_[1])}</span></a>'
    pn += "</nav>"
    # breadcrumb
    crumbs = [f'<li><a href="{root}index.html">Docs</a></li>']
    if page.id != "index":
        first_in_sect = next(pid for pid, _, s in flat if s == sect)
        crumbs.append(f'<li><a href="{root}{page_url(first_in_sect)}">{esc(sect)}</a></li>')
        if page.id.startswith("reference/releases/") and page.id != "reference/releases/index":
            crumbs.append(f'<li><a href="{root}reference/releases/index.html">Release notes</a></li>')
        crumbs.append(f'<li><span aria-current="page">{esc(page.title)}</span></li>')
    bc = '<nav class="crumbs" aria-label="Breadcrumb"><ol>' + "".join(crumbs) + "</ol></nav>"
    # toc
    toc_items = "".join(f'<li class="l{lvl}"><a href="#{hid}">{esc(text)}</a></li>' for lvl, hid, text in page.toc)
    toc = (f'<aside class="toc" aria-labelledby="toc-h"><p class="toc-h" id="toc-h">On this page</p><ul>{toc_items.replace('<a ', '<a class="active" aria-current="location" ', 1)}</ul>'
           f'<p class="toc-top"><a href="#top">Back to top</a></p></aside>') if page.toc else '<aside class="toc empty" aria-hidden="true"></aside>'
    mtoc = (f'<details class="mtoc"><summary>On this page</summary><ul>{toc_items}</ul></details>') if page.toc else ""
    # status
    status_html = page.status_html
    if page.status:
        status_html += badges_for(CAPS, page.status)
    # edit link
    if page.source:
        if page.source_kind == "edit":
            edit = f'<a class="ext edit" href="{GITHUB}/edit/main/{page.source}"><svg aria-hidden="true"><use href="#i-edit"/></svg>Edit this page on GitHub</a>'
        else:
            edit = f'<a class="ext edit" href="{GITHUB}/blob/main/{page.source}"><svg aria-hidden="true"><use href="#i-github"/></svg>Source: {esc(page.source)}</a>'
    else:
        edit = ""
    versions_json = json.dumps([{k: v for k, v in x.items()} for x in versions], separators=(",", ":"))
    desc = page.description or f"Fastc {SHOWN} documentation: {page.title}."
    body = page.body.replace("{ROOT}", root).replace("{VERSION}", SHOWN).replace("{DIRECTORY}", directory)
    title = f"{page.title} — Z27 {SHOWN} docs" if not front else f"Z27 {SHOWN} docs"
    canonical = f"{SITE}/docs/{DIR}/{page_url(page.id)}"
    foot = f'<div class="doc-foot">{edit}<span class="built">Built from fastc {VERSION}{" and main" if NEXT else ""}</span></div>'
    # Positions that depend on the page are set while it is read, before it is
    # first drawn: set later, everything would jump at each change of page.
    at_tab = ("<script>(function(){var d=document,b=d.querySelector('.areas'),a=b.querySelector('[aria-current]'),t='auto';"
              "if(a)b.scrollLeft=a.offsetLeft-b.clientWidth/2+a.offsetWidth/2;"
              "try{t=localStorage.getItem('fastc-theme')||t}catch(e){}d.querySelector('.theme-btn').dataset.mode=t})()</script>")
    # Only the side menu scrolls: scrollIntoView would scroll the window too
    # and lose a #heading the page was opened at.
    at_link = ("<script>(function(){var s=document.getElementById('sidebar'),c=s.querySelector('[aria-current]');if(!c)return;"
               "var y=c.getBoundingClientRect().top-s.getBoundingClientRect().top;"
               "if(y>s.clientHeight*.6)s.scrollTop+=y-s.clientHeight/2})()</script>")
    side = f'''<nav class="sidebar" id="sidebar" aria-label="{here[0]}">
    <div class="side-inner">{"".join(nav_html)}</div>
  </nav>{at_link}
  <div class="scrim" hidden></div>'''
    if front:
        hero, _, rest = body.partition("<!-- end of hero -->")
        main_html = f'''<main id="main" class="front" tabindex="-1">
  <header class="fh"><div>{hero}</div></header>
  <article class="doc">{rest}</article>
  {foot}
</main>'''
    else:
        main_html = f'''<div class="layout">
  {side}
  <main id="main" class="content" tabindex="-1">
    {bc}
    <article class="doc">
      <header class="doc-head">
        <h1>{esc(page.title)}</h1>
        {status_html}
      </header>
      {mtoc}
      {body}
    </article>
    {foot}
    {pn}
  </main>
  {toc}
</div>'''
    return f"""<!doctype html>
<html lang="en" data-root="{root}" data-version="{"next" if NEXT else VERSION}" data-page="{esc(page.id)}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">{'<meta name="robots" content="noindex">' if NEXT else ""}
<title>{esc(title)}</title>
<meta name="description" content="{html.escape(desc)}">
<meta name="theme-color" content="#050d24" media="(prefers-color-scheme: dark)">
<meta name="theme-color" content="#ffffff" media="(prefers-color-scheme: light)">
<meta property="og:title" content="{html.escape(title)}">
<meta property="og:description" content="{html.escape(desc)}">
<meta property="og:type" content="article">
<link rel="canonical" href="{canonical}">
<link rel="icon" href="{FAVICON}">
<link rel="preload" href="/fonts/geist.woff2" as="font" type="font/woff2" crossorigin>
<link rel="preload" href="/fonts/jetbrains-mono.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="{root}assets/docs.css">
<script>(function(){{try{{var t=localStorage.getItem('fastc-theme');if(t==='light'||t==='dark')document.documentElement.dataset.theme=t}}catch(e){{}}}})()</script>
<script src="{root}assets/docs.js" defer></script>
<script type="speculationrules">{{"prerender":[{{"where":{{"and":[{{"href_matches":"/docs/*"}},{{"not":{{"href_matches":"/docs/*/examples/*"}}}},{{"not":{{"href_matches":"*.json"}}}},{{"not":{{"selector_matches":"[download]"}}}}]}},"eagerness":"moderate"}}]}}</script>
</head>
<body>
<a class="skip" href="#main">Skip to content</a>
{ICONS}
<header class="dh" id="top">
  <div class="dh-row">
    {MENU_BUTTON if not front else ""}
    <a class="brand" href="{root}../../index.html" aria-label="Z27 home"><span class="lk"><svg class="bt " viewBox="0 0 5 5" aria-hidden="true"><rect class="on" x="0.060" y="0.060" width="0.88" height="0.88" rx="0.24"/><rect class="on" x="1.060" y="0.060" width="0.88" height="0.88" rx="0.24"/><rect class="zero" x="2.060" y="0.060" width="0.88" height="0.88" rx="0.24"/><rect class="on" x="3.060" y="0.060" width="0.88" height="0.88" rx="0.24"/><rect class="on" x="4.060" y="0.060" width="0.88" height="0.88" rx="0.24"/><rect class="on" x="3.060" y="1.060" width="0.88" height="0.88" rx="0.24"/><rect class="on last" x="2.060" y="2.060" width="0.88" height="0.88" rx="0.24"/><rect class="on" x="1.060" y="3.060" width="0.88" height="0.88" rx="0.24"/><rect class="on" x="0.060" y="4.060" width="0.88" height="0.88" rx="0.24"/><rect class="on" x="1.060" y="4.060" width="0.88" height="0.88" rx="0.24"/><rect class="zero" x="2.060" y="4.060" width="0.88" height="0.88" rx="0.24"/><rect class="on" x="3.060" y="4.060" width="0.88" height="0.88" rx="0.24"/><rect class="on" x="4.060" y="4.060" width="0.88" height="0.88" rx="0.24"/></svg><svg class="lg" viewBox="0 0 8.35 5" aria-hidden="true"><path d="M0.173 4.058L0.136 4.087L0.109 4.116L0.092 4.143L0.075 4.179L0.063 4.226L0.06 4.264L0.063 4.734L0.071 4.77L0.085 4.805L0.104 4.838L0.128 4.867L0.156 4.892L0.188 4.912L0.222 4.927L0.259 4.936L0.302 4.94L3.698 4.94L3.741 4.936L3.805 4.915L3.838 4.896L3.872 4.867L3.896 4.838L3.915 4.805L3.929 4.77L3.937 4.734L3.94 4.298L3.929 4.23L3.912 4.188L3.872 4.133L3.844 4.108L3.812 4.088L3.77 4.071L3.734 4.063L3.698 4.06L2.338 4.059L2.309 4.05L2.274 4.02L2.259 3.993L2.254 3.963L2.262 3.919L2.29 3.882L3.136 3.193L3.298 3.049L3.407 2.94L3.553 2.773L3.636 2.661L3.678 2.598L3.722 2.525L3.786 2.4L3.849 2.245L3.89 2.107L3.91 2.018L3.932 1.87L3.938 1.776L3.937 1.593L3.926 1.479L3.907 1.366L3.882 1.258L3.848 1.15L3.807 1.046L3.759 0.947L3.704 0.851L3.643 0.759L3.575 0.672L3.501 0.59L3.422 0.514L3.337 0.443L3.249 0.378L3.139 0.31L3.042 0.258L2.939 0.212L2.833 0.172L2.724 0.137L2.611 0.109L2.496 0.088L2.378 0.072L2.27 0.064L2.142 0.06L1.747 0.062L1.518 0.08L1.406 0.095L1.298 0.116L1.178 0.146L1.074 0.178L0.984 0.211L0.885 0.254L0.791 0.303L0.684 0.369L0.608 0.423L0.526 0.491L0.435 0.582L0.375 0.652L0.31 0.739L0.241 0.853L0.193 0.951L0.157 1.04L0.122 1.149L0.095 1.259L0.079 1.369L0.082 1.414L0.091 1.45L0.106 1.484L0.144 1.538L0.177 1.568L0.209 1.587L0.271 1.609L0.314 1.614L0.713 1.626L0.756 1.624L0.791 1.616L0.825 1.603L0.857 1.585L0.906 1.542L0.927 1.512L0.946 1.473L0.97 1.384L0.998 1.308L1.033 1.242L1.064 1.2L1.107 1.153L1.145 1.121L1.212 1.076L1.262 1.05L1.356 1.012L1.42 0.992L1.544 0.965L1.621 0.954L1.779 0.942L2.221 0.942L2.295 0.949L2.425 0.97L2.494 0.987L2.6 1.024L2.662 1.052L2.749 1.103L2.797 1.138L2.865 1.198L2.902 1.24L2.956 1.314L2.996 1.39L3.018 1.446L3.042 1.531L3.053 1.594L3.06 1.7L3.056 1.776L3.044 1.858L3.016 1.962L2.973 2.06L2.913 2.159L2.834 2.262L2.767 2.337L2.656 2.445L2.528 2.554z"/><path transform="translate(4.35)" d="M0.302 0.06L0.259 0.064L0.222 0.073L0.188 0.088L0.133 0.128L0.108 0.156L0.088 0.188L0.071 0.23L0.063 0.266L0.06 0.698L0.063 0.734L0.071 0.77L0.088 0.812L0.128 0.867L0.162 0.896L0.222 0.927L0.259 0.936L0.302 0.94L2.856 0.94L2.886 0.945L2.914 0.958L2.936 0.979L2.95 1.006L2.956 1.036L2.948 1.08L1.39 4.601L1.376 4.641L1.369 4.706L1.373 4.743L1.385 4.785L1.4 4.818L1.421 4.849L1.445 4.876L1.499 4.913L1.533 4.927L1.568 4.936L1.611 4.94L2.042 4.94L2.087 4.936L2.125 4.925L2.161 4.909L2.194 4.887L2.217 4.866L2.242 4.835L2.264 4.795L3.92 1.065L3.937 1.006L3.94 0.967L3.94 0.302L3.936 0.259L3.927 0.222L3.912 0.188L3.892 0.156L3.867 0.128L3.838 0.104L3.805 0.085L3.77 0.071L3.702 0.06z"/></svg></span></a>
    <a class="brand-docs" href="{root}index.html">Docs</a>
    <div class="ver" data-versions='{html.escape(versions_json)}'>
      <button class="ver-btn" type="button" aria-haspopup="listbox" aria-expanded="false" aria-label="Version {SHOWN}, change version"><span>{"main" if NEXT else "v" + VERSION}</span><svg aria-hidden="true"><use href="#i-chev"/></svg></button>
      <ul class="ver-menu" role="listbox" aria-label="Documentation versions" hidden></ul>
    </div>
    <button class="search-btn" type="button" aria-label="Search the docs" aria-keyshortcuts="/ Control+K Meta+K"><svg aria-hidden="true"><use href="#i-search"/></svg><span class="search-ph">Search the docs</span><kbd class="kbd-hint">/</kbd></button>
    <nav class="dh-links" aria-label="Site">
      <a href="{root}../../index.html">Home</a>
      <a href="{root}../../versions.html">Versions</a>
      <a class="gh" href="{GITHUB}" aria-label="Fastc on GitHub"><svg aria-hidden="true"><use href="#i-github"/></svg></a>
    </nav>
    <button class="icon-btn theme-btn" type="button" aria-label="Theme: system"><svg class="ti ti-auto" aria-hidden="true"><use href="#i-auto"/></svg><svg class="ti ti-light" aria-hidden="true"><use href="#i-sun"/></svg><svg class="ti ti-dark" aria-hidden="true"><use href="#i-moon"/></svg></button>
  </div>
  <nav class="areas" aria-label="Documentation"><ul>{tabs}</ul></nav>
</header>{at_tab}
<div class="banner-slot"></div>
{main_html}
<div class="search" role="dialog" aria-modal="true" aria-label="Search the docs" hidden>
  <div class="search-box">
    <div class="search-field"><svg aria-hidden="true"><use href="#i-search"/></svg>
      <input type="search" placeholder="Search {html.escape('functions, keywords, guides…')}" aria-label="Search" role="combobox" aria-expanded="true" aria-controls="search-results" aria-autocomplete="list" autocomplete="off" spellcheck="false">
      <button class="icon-btn search-close" type="button" aria-label="Close search"><kbd>Esc</kbd></button></div>
    <ul class="search-results" id="search-results" role="listbox" aria-label="Results"></ul>
    <p class="search-foot"><span><kbd>↑</kbd><kbd>↓</kbd> to move</span><span><kbd>Enter</kbd> to open</span><span><kbd>Esc</kbd> to close</span></p>
  </div>
</div>
</body>
</html>
"""


def page_text(page: Page) -> list[dict]:
    """Search entries for a page: one per h2/h3 section, its text."""
    body = page.body
    entries = []
    # split at h2/h3 openings
    pieces = re.split(r'(<h[23] id="[^"]+">.*?</h[23]>)', body, flags=re.S)
    cur_h, cur_a = "", ""
    buf = pieces[0]

    def flush(h, a, text):
        t = re.sub(r"<pre.*?</pre>", " ", text, flags=re.S)
        t = re.sub(r"<[^>]+>", " ", t)
        t = html.unescape(re.sub(r"\s+", " ", t)).strip()
        if h or t:
            entries.append({"t": page.title, "h": h, "a": a, "x": t[:600]})
    for k in range(1, len(pieces), 2):
        flush(cur_h, cur_a, buf)
        m = re.match(r'<h[23] id="([^"]+)">(.*?)</h[23]>', pieces[k], re.S)
        cur_a = m.group(1)
        cur_h = html.unescape(re.sub(r"<[^>]+>", "", re.sub(r'<a class="anchor".*?</a>', "", m.group(2)))).strip()
        buf = pieces[k + 1] if k + 1 < len(pieces) else ""
    flush(cur_h, cur_a, buf)
    return entries


CAPS: dict = {}


def check_links(pages: dict[str, Page], failures: list[str]) -> None:
    known = {pid: p for pid, p in pages.items()}
    for pid, p in pages.items():
        body = p.body.replace("{ROOT}", rel_root(pid))
        base = Path(pid).parent
        # code and program output may show HTML; only real links count
        for href in re.findall(r'href="([^"]+)"', re.sub(r"<pre\b.*?</pre>", "", body, flags=re.S)):
            href = html.unescape(href)
            if href.startswith(("http://", "https://", "mailto:")):
                continue
            if href.startswith("#"):
                if href[1:] and href[1:] not in p.ids and f'id="{href[1:]}"' not in body:
                    failures.append(f"{pid}: link to missing anchor {href}")
                continue
            path, _, frag = href.partition("#")
            target = os.path.normpath(os.path.join(str(base), path))
            if target.startswith("../"):
                # outside this version folder: website/ or docs/
                real = os.path.normpath(os.path.join(str(DOCS / DIR / base), path))
                if not Path(real).exists():
                    failures.append(f"{pid}: link to missing file {href}")
                continue
            if target.endswith(".html"):
                tid = target[:-5]
                if tid not in known:
                    failures.append(f"{pid}: link to missing page {href}")
                elif frag and frag not in known[tid].ids and f'id="{frag}"' not in known[tid].body:
                    failures.append(f"{pid}: link to missing anchor {href}")
            else:
                if not (DOCS / DIR / target).exists() and not (DOCS / target).exists():
                    failures.append(f"{pid}: link to missing file {href}")


def fingerprint_assets(out: Path) -> None:
    """Content hashes in the asset URLs, so the site can serve them with a
    year's cache (website/vercel-native/vercel.json) and a page never meets
    a stale stylesheet, script or search index."""
    def h(path: Path) -> str:
        return hashlib.sha256(path.read_bytes()).hexdigest()[:12]
    js = out / "assets" / "docs.js"
    text = js.read_text()
    token = "'search-index.js'"
    if token not in text:
        raise SystemExit("docs.js no longer loads 'search-index.js'; update fingerprint_assets")
    js.write_text(text.replace(token, f"'search-index.js?v={h(out / 'search-index.js')}'"))
    css_v, js_v = h(out / "assets" / "docs.css"), h(js)
    for page in out.rglob("*.html"):
        t = page.read_text()
        t2 = t.replace('assets/docs.css">', f'assets/docs.css?v={css_v}">').replace('assets/docs.js" defer>', f'assets/docs.js?v={js_v}" defer>')
        if t2 != t:
            page.write_text(t2)


def redirect_html(target: str, title: str) -> str:
    # Absolute, so `/docs` without its trailing slash still lands on the page.
    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{esc(title)}</title>
<meta http-equiv="refresh" content="0; url={target}">
<link rel="canonical" href="{SITE}{target}">
<meta name="robots" content="noindex">
<script>location.replace({json.dumps(target)}+location.hash)</script>
<style>body{{font:16px/1.6 system-ui,sans-serif;background:#050d24;color:#eef3ff;display:grid;place-items:center;min-height:100vh;margin:0}}a{{color:#8db8ff}}@media (prefers-color-scheme:light){{body{{background:#ffffff;color:#08122f}}a{{color:#0047ab}}}}</style>
</head>
<body><p>Opening the documentation for Fastc {VERSION}: <a href="{target}">continue</a>.</p></body>
</html>
"""


def update_sitemap(pages: list[str]) -> None:
    sm = WEBSITE / "sitemap.xml"
    text = sm.read_text()
    block = "  <!-- docs:start (written by website/docs/_source/build.py) -->\n" + "".join(
        f"  <url><loc>{SITE}/docs/v{VERSION}/{page_url(p)}</loc></url>\n" for p in pages) + "  <!-- docs:end -->\n"
    if "<!-- docs:start" in text:
        text = re.sub(r"  <!-- docs:start.*?<!-- docs:end -->\n", lambda m: block, text, flags=re.S)
    else:
        text = text.replace("</urlset>", block + "</urlset>")
    sm.write_text(text)


# main's docs in the version list: listed first, never the latest.
NEXT_ENTRY = {"version": "next", "path": "next/", "label": "main (unreleased)", "kind": "docs", "date": "", "latest": False, "unreleased": True}


def main() -> int:
    global VERSION, CAPS, DIR, SHOWN, NEXT
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--next", action="store_true", help="build main's docs into website/docs/next/, marked unreleased, leaving the release's docs as they are")
    ap.add_argument("--fastc", default=os.environ.get("FASTC") or shutil.which("fastc") or "fastc")
    ap.add_argument("--no-run", action="store_true", help="check examples but don't run them (faster; the pages then show no output)")
    ap.add_argument("--only", help="build only pages whose id starts with this (for writing; links aren't checked)")
    a = ap.parse_args()
    fastc = Compiler(a.fastc)
    ver = fastc.out("--version").strip()
    m = re.match(r"fastc (\d+\.\d+\.\d+)", ver)
    if not m:
        raise SystemExit(f"unexpected version output: {ver}")
    VERSION = m.group(1)
    NEXT = a.next
    DIR, SHOWN = ("next", "main (unreleased)") if NEXT else (f"v{VERSION}", VERSION)
    caps = fastc.json("capabilities", "--json")
    CAPS = caps
    ctx = Ctx(fastc, caps, not a.no_run)
    entries = parse_changelog()
    releases = [v for v, _, _ in entries if v != "Unreleased"]
    if releases[0] != VERSION and not NEXT:
        print(f"note: CHANGELOG's newest release is {releases[0]}, the compiler is {VERSION}", file=sys.stderr)
    make_nav(releases)

    # feature -> page map from front matter, for the status table
    for mdp in PAGES.rglob("*.md"):
        meta, _ = parse_front(mdp.read_text())
        pid = mdp.relative_to(PAGES).with_suffix("").as_posix()
        for k in (meta.get("status") or "").split(","):
            k = k.strip()
            if k and ":" not in k:
                FEATURE_PAGES.setdefault(k, "{ROOT}" + page_url(pid))
    for mdp in PAGES.rglob("*.md"):
        for k in re.findall(r"^@status (.*)$", mdp.read_text(), re.M):
            pid = mdp.relative_to(PAGES).with_suffix("").as_posix()
            for key in k.split():
                if ":" not in key:
                    FEATURE_PAGES.setdefault(key, "{ROOT}" + page_url(pid))

    pages: dict[str, Page] = {}
    flat: list[tuple[str, str, str]] = []
    for sect, items in NAV:
        for pid, title in items:
            flat.append((pid, title, sect))
    rel = release_pages(ctx, entries)
    for p in rel:
        if p.id != "reference/releases/index":
            flat.append((p.id, p.title, "Reference"))
    # keep release pages after the index in reading order
    flat_sorted = []
    for item in flat:
        if item[0].startswith("reference/releases/") and item[0] != "reference/releases/index":
            continue
        flat_sorted.append(item)
        if item[0] == "reference/releases/index":
            flat_sorted.extend((p.id, p.title, "Reference") for p in rel if p.id != "reference/releases/index")
    flat = flat_sorted

    for pid, title, sect in flat:
        if a.only and not pid.startswith(a.only):
            continue
        if pid == "std/index":
            p = std_index(ctx)
        elif pid.startswith("std/"):
            p = std_page(ctx, pid[4:])
        elif pid.startswith("builtins/"):
            recv = next(r for r in RECEIVERS if r.lower() == pid[9:])
            p = builtin_page(ctx, recv)
        elif pid == "tools/cli":
            p = cli_page(ctx)
        elif pid == "reference/status":
            p = status_page(ctx)
        elif pid == "guides/recipes":
            p = recipes_page(ctx)
        elif pid.startswith("reference/releases/"):
            p = next(x for x in rel if x.id == pid)
        else:
            p = load_md_page(ctx, pid, title)
        p.section = sect
        pages[pid] = p
        print(f"  {pid}", file=sys.stderr)

    # unused examples are a mistake: every file in examples/ is on a page
    for f in sorted(EXAMPLES.rglob("*.fc")):
        r = f.relative_to(EXAMPLES).as_posix()
        if r not in ctx.examples_used and not a.only and "/lib/" not in r and not any(seg.startswith("_") for seg in r.split("/")):
            # module files of a project example are allowed: they're checked through their entry
            if not (f.parent / "fastc.toml").exists() and not any((pp / "fastc.toml").exists() for pp in f.parents if EXAMPLES in pp.parents or pp == EXAMPLES):
                ctx.failures.append(f"example {r} isn't used by any page")

    if not a.only:
        check_links(pages, ctx.failures)
    if ctx.failures:
        print("\nThe docs build failed:", file=sys.stderr)
        for f in ctx.failures:
            print("  - " + f, file=sys.stderr)
        return 1

    # versions
    versions = [{"version": VERSION, "path": f"v{VERSION}/", "label": f"v{VERSION}", "kind": "docs",
                 "date": next(d for v, d, _ in entries if v == VERSION), "latest": True}]
    for v, d, _ in entries:
        if v in ("Unreleased", VERSION):
            continue
        if (DOCS / f"v{v}" / "index.html").exists():
            # an older release built before: its own folder stays, frozen
            versions.append({"version": v, "path": f"v{v}/", "label": f"v{v}", "kind": "docs", "date": d, "latest": False})
        else:
            versions.append({"version": v, "path": f"v{VERSION}/reference/releases/{v}.html", "label": f"v{v}",
                             "kind": "notes", "date": d, "latest": False})
    flat_pages = [(pid, t, s) for pid, t, s in flat if pid in pages]

    if NEXT:
        # The release's list, kept, with this build added at its top.
        published = json.loads((DOCS / "versions.json").read_text())
        versions = [NEXT_ENTRY] + [v for v in published["versions"] if v.get("version") != "next"]
    elif (DOCS / "next" / "index.html").exists():
        versions = [NEXT_ENTRY] + versions
    out = DOCS / DIR
    if not a.only:
        shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True, exist_ok=True)
    (out / "assets").mkdir(exist_ok=True)
    for f in ASSETS.iterdir():
        shutil.copy(f, out / "assets" / f.name)
    search = []
    for pid, p in pages.items():
        html_text = render(p, flat_pages, versions)
        dest = out / page_url(pid)
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(html_text)
        sect = p.section
        # an API, command or recipe entry stands for its section: drop the
        # heading entry for the same anchor, so a search shows it once
        own = {e["a"] for e in p.search}
        for e in page_text(p):
            if e["a"] in own or (e["a"].endswith("-h") and e["a"][:-2] in own):
                continue
            e.update({"u": page_url(pid), "s": sect})
            search.append(e)
        for e in p.search:
            e = dict(e)
            e.update({"u": page_url(pid), "s": sect})
            search.append(e)
    # compact search index
    keys = ["t", "h", "u", "a", "s", "x", "k"]
    rows = [[e.get(k, "") for k in keys] for e in search]
    (out / "search-index.js").write_text(
        "/* Search index for the Fastc " + SHOWN + " docs, written by website/docs/_source/build.py. */\n"
        "window.FASTC_SEARCH={keys:" + json.dumps(keys) + ",rows:" + json.dumps(rows, ensure_ascii=False, separators=(",", ":")) + "};\n")
    fingerprint_assets(out)
    (out / "examples").exists() and shutil.rmtree(out / "examples")
    shutil.copytree(EXAMPLES, out / "examples", ignore=shutil.ignore_patterns("*.db", "*.db-*", ".fastc*"))
    if NEXT and not a.only:
        published["versions"] = versions
        (DOCS / "versions.json").write_text(json.dumps(published, indent=2) + "\n")
    elif not a.only:
        (DOCS / "versions.json").write_text(json.dumps({"latest": VERSION, "versions": versions}, indent=2) + "\n")
        (DOCS / "index.html").write_text(redirect_html(f"/docs/v{VERSION}/index.html", "Fastc documentation"))
        (DOCS / "latest").mkdir(exist_ok=True)
        (DOCS / "latest" / "index.html").write_text(redirect_html(f"/docs/v{VERSION}/index.html", "Fastc documentation (latest)"))
        update_sitemap([pid for pid, _, _ in flat_pages])
    print(f"built {len(pages)} pages, {len(search)} search entries, {len(ctx.examples_used)} examples "
          f"({ctx.example_runs} run) into {out.relative_to(REPO)}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
