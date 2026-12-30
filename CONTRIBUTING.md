# Contributing to Z27

Z27 is the new name of Fastc; until 0.4.0 the command and this repository keep
the old one.

Thank you for helping. A small, tested change with a clear reason is the
easiest kind to accept.

**In five steps:** open an issue for anything big · make the change with a test ·
run the tests of what you changed · sign off your commit with `git commit -s` ·
open a pull request that says what you ran.

## Good places to start

- A program that should compile and doesn't, or an error message that didn't help.
- An example or a page of the [documentation](website/docs/_source/pages) that
  confused you.
- A missing test: programs with their expected output are the easiest kind to add.

## Before you write code

- **A security problem:** don't open an issue or a pull request. Report it
  privately, as [SECURITY.md](SECURITY.md) says.
- **A bug:** open an issue with the smallest program that shows it, what you
  expected, what happened and `fastc --version`.
- **A change to the language or a public API:** open an issue first. Such a
  change starts as a design record in [docs/adr](docs/adr/), and updates its
  tooling, examples and documentation in the same batch
  ([the contract](docs/language-change-contract.md)).

## Making the change

[AGENTS.md](AGENTS.md) describes the repository, for people as much as for
agents. In short:

```sh
cargo install --path crates/cli --no-default-features --locked --force
cargo test -p fastc_check          # the crate you changed
bash scripts/gate.sh               # everything, over an hour
```

A pull request says what changed, why, and which tests you ran with their
results. If you didn't run something, say so. Fastc takes no outside Rust
packages without a design record
([section 6 of the security guidelines](docs/security-guidelines.md)).

## Sign off your commits

Each commit from outside the project needs a line saying that you have the
right to contribute it. By adding it you agree to the
[Developer Certificate of Origin](DCO), a short text used by Linux and many
other projects:

```text
Signed-off-by: Ada Example <ada@example.com>
```

`git commit -s` writes it for you, from your git name and e-mail address,
which become public. To add it to commits you already made:
`git rebase --signoff origin/main`.

You keep the copyright in what you write. It's licensed as the rest of the
project is, under [Apache-2.0 with the Runtime Library Exception](LICENSE),
as section 5 of that licence says. There is no other agreement to sign.

**If you write software for a living,** check that your employer doesn't
own what you write in your own time before you sign off.

## Code from somewhere else, or from an AI tool

- **Copied or adapted code:** say where it came from and under which licence,
  in the pull request. Code under the GPL, LGPL or AGPL can't be taken.
- **AI tools** are welcome. A person submits the change and signs it off:
  read it, understand it, test it, and be able to answer questions about it.
  Say in the pull request which parts a tool wrote.

## The name

The licence covers the code. The name and the logo have their own short
rules: [TRADEMARKS.md](TRADEMARKS.md).
