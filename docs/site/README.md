# The documentation on z27.dev

The website lives in its own repository. What it says about the language is
written and checked here, next to the compiler it describes:

- `pages/`: the hand-written pages
- `examples/`: every program they show
- `build.py`: checks and runs the examples, asks the compiler for the
  reference pages, and stops at a broken link
- `agent-resources.sh`: the agent guide, capabilities and full context of a
  release
- [`playground/`](../../playground): the compiler in the browser

The results go to `target/site/` and are not committed. For a release, with
its compiler installed:

```sh
python3 docs/site/build.py
docs/site/agent-resources.sh
playground/build.sh
```

The website's repository then imports that folder.
