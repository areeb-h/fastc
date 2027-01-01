---
title: Packages
description: Dependencies from git or a folder, pinned in fastc.lock, with fastc add, sync and verify.
status: packages, cmd:add, cmd:sync, cmd:verify
---
:::warning Experimental
Packages are experimental. There is no package registry.
:::

A project depends on other Fastc projects from git or a local folder:

```sh
$ fastc add json --git https://example.com/fastc-json.git --rev 1f3c9a2…
$ fastc add util --path ../util
```

`fastc add` writes the dependency into `fastc.toml` and pins it, with hashes, in `fastc.lock`. Commit both.

- `import json.{parse}` loads the package's `lib.fc`; `import json.value` loads its `value.fc`.
- Only `export`ed names are visible, and a package imports only its own dependencies.
- `fastc sync` fetches what `fastc.lock` pins and locks new dependencies; `fastc verify` checks the packages against the lock.
- Git dependencies are fetched with `git` (`fastc doctor` shows which one).

See [Projects](../getting-started/projects.html) for `fastc.toml` and modules.
