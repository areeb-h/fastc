---
title: Feature status
description: Every language feature, std module and command with its level, as fastc capabilities --json reports it.
---
Each feature has a level. The tables below are generated from `fastc capabilities --json` of the compiler these pages were built with, so they say exactly what it says.

| Level | Means |
|---|---|
| Stable | Covered by compatibility promises. Nothing is Stable yet. |
| Preview | Reported as `supported`: shipped, tested, documented; may still change before 1.0 with a migration note. |
| Experimental | Shipped behind no flag, but its syntax or API may change in any release. |
| In progress | Partly built; not a shipped contract. |
| Not available | Not shipped. |

Check the level before relying on a feature, and run `fastc capabilities --json` on your own compiler: a newer one may differ.
