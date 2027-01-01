---
title: Roadmap
description: Proposals and planned work. Nothing on this page exists in the shipped compiler.
---
:::danger Not shipped
Everything on this page is a proposal or planned work. None of it works in fastc {VERSION}: don't write this syntax, and don't expect these APIs. The rest of these docs describe only what ships.
:::

New features are on hold while what already ships is made stable: fixes, reviews, tests and documentation come first.

## Proposals

| Topic | State |
|---|---|
| Decimals past 38 digits, and in SQL ([ADR 0086](https://github.com/areeb-h/fastc/blob/main/docs/adr/0086-decimal.md)) | planned; [decimals up to 38 digits](../language/types.html#exact-decimals) exist |
| Decimals as JSON strings, exact splitting of amounts | proposed |
| Units: money by currency, quantities by unit | idea, no design yet |
| Post-quantum cryptography | idea, no design yet |
| An XML module, `std.xml` | proposed |
| Format blocks | proposed |
| Type aliases | proposed |
| Numerical foundations (ADR 0064): tensors and numeric syntax | accepted direction; not available |

## Planned work

From the repository's [next batches](https://github.com/areeb-h/fastc/blob/main/docs/next-batches.md):

- **A better `fastc.toml`.** Typed manifest errors in the `--json-v1` format, a JSON Schema for editors, `fastc explain project`, formatting of manifests. Nothing of it is implemented yet.
- **Numeric code.** A per-call thread limit or in-place forms for std.par, generic number types, and nested arrays in std.par workers.
- **Editor.** Publishing the VS Code extension to a marketplace; completion and navigation.
- **Long string literals** across lines.

Concurrency syntax, a package registry and a stable concurrency API aren't available (`fastc capabilities --json` reports `stable_concurrency_api` and `package_registry` as not available).
