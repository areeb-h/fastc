---
title: Agents
description: The offline reference, recipes and JSON interfaces that coding agents use to write Fastc.
status: cmd:agent, cmd:capabilities
---
Fastc is built to be written by coding agents as well as people. Everything an agent needs is in the compiler, offline:

| Command | Gives |
|---|---|
| `fastc agent cheatsheet` | one-page syntax, anti-pattern table, working mini-system and recipe picker (~4 KB, fits any model) |
| `fastc agent topic start` | the discovery checklist and the best approach for common tasks |
| `fastc agent` | the whole reference (`--json` for JSON) |
| `fastc agent topics`, `fastc agent topic NAME` | the reference by section |
| `fastc agent context BYTES TOPIC…` | whole sections fitting a byte budget, as JSON |
| `fastc agent recipes`, `fastc agent recipe NAME` | 26 complete programs that are checked, run and tested ([Recipes](../guides/recipes.html)) |
| `fastc capabilities --json` | every feature, command and std module with its level ([Feature status](../reference/status.html)) |
| `fastc docs std.MODULE --json`, `--source` | a std module's API and its source |
| `fastc check FILE --json-v1` | diagnostics as JSON with exact fix hints ([Diagnostics](diagnostics.html#json-v1)) |
| `fastc symbols FILE --json --locals` | checked declarations and local types |

The sections of the reference:

@cmd agent topics

## The loop

1. Run `fastc agent cheatsheet` (fits any context window) and copy the closest recipe with `fastc agent recipe NAME > app.fc`.
2. Check std APIs with `fastc docs std.MODULE --json` rather than guessing.
3. Write unit and property tests, then loop on `fastc check app.fc --json-v1`, `fastc fmt`, `fastc test`, and `fastc run`.

In `fastc capabilities --json`, `supported` means Preview, not Stable; `experimental` may change; `in_progress` and `not_available` aren't shipped. Don't write syntax from design documents or the roadmap: the compiler's diagnostics and checked examples are the authority.

## Context for a model

`fastc agent context 8192 workflow resources` returns `fastc.agent.context.v1` JSON with complete sections in the order asked, within the byte budget (128 to 262,144 bytes). An unknown or repeated topic, an empty request or a budget too small exits 2 with nothing on stdout.

## Everything in one file

The site also serves [`llms-full.txt`]({ROOT}../../llms-full.txt) and the [agent guide]({ROOT}../../agent-guide.md) for tools that read a site rather than run a compiler.
