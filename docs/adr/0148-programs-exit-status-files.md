# ADR 0148: Starting programs, the exit status, and working with files

- **Status:** Accepted 2027-01-02 by the owner, with the recommended answer
  to each question at the end. Nothing here is implemented; nothing is
  built before 0.4.0 is on `main`.
- **Builds on:** ADR 0074 and ADR 0094 (std.process and std.fs, which left
  these undecided), ADR 0042 (C shims), ADR 0112 section 3 (what the
  compiler's commands need before they can leave Rust).
- **Revises, once built:** std.fs's `FsError`, which is Preview (section 4).

## Context

The checker and the C generator have Fastc ports. The commands (`build`,
`run`, `test`, `fmt`, `add`) don't, because a Fastc program can't start the
C compiler, can't end with status 2, and can't make a folder. Any
command-line tool meets the same walls.

What the Rust commands use today, tests left out, decides what is
offered. Nothing is added because other languages have it.

| The commands need to | Where | Offered as |
|---|---|---|
| run a tool and read its output | `cc`, `git`, `pg_config`, explain | `process.run` |
| the same, several at once | the runtime build, modules, `test` | `process.run_all` |
| run a tool that prints for itself | client views | `process.run_shown` |
| become another program | `fastc run` | `process.become` |
| know which file a name on `PATH` is | the cache's key | `process.find` |
| end with a chosen status | every command | `process.set_status` |
| know the current folder, its own file, its process id | cache, `doctor`, packages | `process.folder`, `program_path`, `id` |
| look at size, times, owner, links, mode | cache checks | `fs.info` |
| read a folder | `test`, `fmt`, packages | `fs.list` |
| make and remove folders and files, rename | cache, packages | `fs.create_folder`, `create_folders`, `remove_file`, `remove_tree`, `rename` |
| write a file nobody sees half of | everything written | `fs.replace`, `fs.create` |
| write into `/dev/null` or a pipe | `-o PATH` | `fs.write_special` |
| hold a lock between processes | cache | `fs.locked` |
| work in a folder that is removed after | cache, packages | `fs.in_temp_folder` |

## 1. Starting programs

```fastc
export type Environment =
    Inherited
    | InheritedWith(set: [(str, str)])
    | Only(variables: [(str, str)])

export type Command(
    program: str,
    environment: Environment,
    args: [str] = [],
    folder: str = ".",
    input: [byte] = [],
    shown_as: str = "",
    timeout: Duration? = none,
    max_output: int = 16777216
)

export type End = Exited(code: int) | Killed(signal: int) | TimedOut | TooMuchOutput
export type Finished(end: End, output: [byte], errors: [byte], time: Duration)
export type ProcessError =
    ProgramNotFound(program: str) | ProgramDenied(program: str)
    | InvalidCommand(program: str, reason: str) | ProcessFailed(program: str, code: int)
export type Ran = Completed(finished: Finished) | NotStarted(error: ProcessError)

export fn run(c: Command) -> Finished fails ProcessError
export fn run_all(commands: [Command], at_once: int = 4) -> [Ran]
export fn run_shown(c: Command) -> End fails ProcessError
export fn become(c: Command) fails ProcessError
export fn find(program: str) -> str?
```

```fastc
fn compile(cc: str, source: str, out: str) fails BuildError {
    command = Command(program: cc, environment: Inherited, args: ["-O2", source, "-o", out])
    done = process.run(command) catch fail BuildError("can't run `{cc}`")
    match done.end {
        Exited(0) => print("built {out} in {done.time}")
        _ => fail BuildError(done.errors.to_str() catch "the C compiler failed")
    }
}
```

- **Never a shell.** A command is a program and a list of arguments; there
  is no form that takes a command line. A space, `;` or `$(…)` in an
  argument is text. An executable file with no `#!` line isn't handed to
  `/bin/sh`, as `execvp` would do: it is `ProcessFailed` (ENOEXEC).
- **Starting isn't succeeding.** `run` fails only when the program didn't
  start. A program that ran and exited 1 is `Exited(1)`, a value to look
  at, since 1 means "no match" to one tool and "broken" to another.
- **The environment is always written.** `environment` has no default, so
  a server that starts a tool has said whether the tool gets its database
  password. `Inherited` passes everything, also values that aren't UTF-8.
- **Finding the program.** A name without `/` is looked up in the caller's
  `PATH`. Empty and relative entries of `PATH` are skipped, so a program
  planted in the current folder is never picked up. A path with `/` is
  taken from the caller's folder, not from `folder`. `find` gives the file
  that `run` would start.
- **Input and output.** The child reads `input` and then the end of input;
  `input` is empty unless given, so a tool never waits for a terminal.
  Both outputs are read while it runs, so a full pipe can't block either
  side. A child that stops reading doesn't end the caller (no SIGPIPE).
- **Limits.** Past `timeout` the child is killed and the end is
  `TimedOut`; past `max_output` bytes, both outputs together, it is
  `TooMuchOutput`. What was read until then is kept in both cases. There
  is no timeout unless one is given: a C compiler may take minutes.
- **Only the child is waited for.** A program the child left running
  doesn't hold up `run`, and isn't killed by a timeout either.
- **What the child gets.** Its three standard streams and no other open
  file, whatever a C library left open; default signal handling.
- **`run_all`** keeps at most `at_once` running and gives the results in
  the order of the commands, so a build that compiles in parallel prints
  the same errors every time. One that can't start is `NotStarted` and
  doesn't stop the others.
- **`run_shown`** leaves the child the caller's own input, output and
  errors. What was printed before is written out first. A command with
  `input` is refused as `InvalidCommand`.
- **`become`** replaces the running program, as `fastc run` needs: the
  process id, the terminal and signals then belong to the new program.
  It returns only by failing. Open `region`s and values aren't released,
  as the process's memory goes with it. `shown_as` is the name the program
  sees as its own; `input` and `timeout` are refused here.
- **Errors quote the program, never its arguments or variables**, which may
  hold secrets. A NUL byte in any of them, a variable name that is empty or
  holds `=`, and a `folder` that isn't one are `InvalidCommand`.
- **They block.** None is a point where a function suspends (ADR 0107). A
  std.http worker that calls `run` serves nobody else meanwhile.

Not offered: a handle to a running child, pipes between two children,
talking to a child while it runs, sending signals. No command needs them.

## 2. The exit status

```fastc
export fn set_status(code: int)
```

```fastc
fn main() fails {
    process.set_status(check(paths)?)
}
```

`set_status` says what the program ends with when `main` returns. It
doesn't end the program. So a command returns its status to `main`, as the
Rust ones do; files close, locks and temporary folders go, output is
written, and a debug build still looks for leaks.

- The last call counts. Outside 0 to 255 it panics: the system would cut
  the number, and 256 would read as success.
- An error that leaves `main` still ends with 1, and a panic with 101.
- Under `fastc test` it changes nothing. In a std.http worker it is that
  worker's own.
- Only a program that imports std.process gets other C than today.

An `exit(code)` that ends the program from anywhere isn't offered. It would
skip all of the above, and the checker would need a type for an expression
that never gives a value. Where the Rust commands exit from the middle, a
setting or an argument was refused; those become functions that fail.

## 3. Where the program is

```fastc
export fn id() -> int
export fn folder() -> str fails ProcessError
export fn program_path() -> str fails ProcessError
```

The process's id, its current folder, and the file it was started from.
Changing the current folder isn't offered: it would change what every
relative path means, in all of the program. `Command.folder` sets the
child's.

## 4. Files and folders

```fastc
export type Access = Shared | Private | Executable
export type Item(name: str, entry: Entry)
export type Info(
    entry: Entry, size: int, mode: int, owner: int, links: int,
    device: int, inode: int, modified: Time, changed: Time
)
export type LockBusy(path: str)

export fn info(path: str, follow: bool = true) -> Info fails FsError
export fn list(path: str, max: int = 100000) -> [Item] fails FsError

export fn create(path: str, data: [byte], access: Access = Shared) fails FsError
export fn replace(path: str, data: [byte], access: Access = Shared) fails FsError
export fn write_special(path: str, data: [byte]) fails FsError
export fn rename(from: str, to: str) fails FsError

export fn create_folder(path: str, access: Access = Shared) fails FsError
export fn create_folders(path: str, access: Access = Shared) fails FsError
export fn remove_file(path: str) fails FsError
export fn remove_tree(path: str) fails FsError

export fn locked[T, E](path: str, wait: Duration, work: fn() -> T fails E) -> T fails FsError | LockBusy | E
export fn in_temp_folder[T, E](inside: str, work: fn(str) -> T fails E) -> T fails FsError | E
```

`read` and `read_text` gain `max: int? = none`; a longer file is
`Other(path, EFBIG)`.

```fastc
fn cached(cache: str, key: str, source: str) -> str fails {
    entry = "{cache}/{key}"
    if not fs.exists("{entry}/program") {
        fs.create_folders(cache, access: Private)?
        fs.locked("{entry}.lock", seconds(120), () => build_into(cache, entry, source)?)?
    }
    "{entry}/program"
}

# Run holding the entry's lock: another process may have built it meanwhile.
fn build_into(cache: str, entry: str, source: str) -> bool fails {
    if fs.exists("{entry}/program") {
        return false
    }
    fs.in_temp_folder(cache, folder => publish(folder, entry, source)?)?
}

fn publish(folder: str, entry: str, source: str) -> bool fails {
    compile("cc", source, "{folder}/program")?
    fs.rename(folder, entry)?
    true
}
```

- **Three ways to write, by what may be there.** `create` refuses a path
  that exists, a link included. `replace` writes a new file beside the old
  one and renames it over, so a reader sees the old bytes or the new ones;
  a link is replaced, not followed. `write` stays as it is.
  `write_special` writes into a device, a pipe or a socket, decided on the
  file it opened, and refuses a regular file and a folder.
- **`Access`** says who may use what is made, before the process's own
  `umask`: `Shared` as today, `Private` its owner only, `Executable` a
  program. Changing the mode of a file that exists isn't offered.
- **`list`** gives names in byte order, without `.` and `..`, links not
  followed. A name that isn't UTF-8 is `NotUtf8`: skipping it would hide a
  file from a hash. More than `max` names is `Other(path, EOVERFLOW)`.
- **`remove_tree`** removes a folder and all in it. It never follows a
  link, also one swapped in while it runs, by opening each folder from its
  parent. Given a link or a file it fails with `NotDirectory`. It refuses
  `""`, `/`, `.` and any path ending in `..`.
- **`create_folders`** makes the missing parents; a folder that is there is
  no error, and its access isn't changed. `create_folder` makes one and
  refuses one that exists.
- **`locked`** holds an advisory lock on a file, made `Private` when
  missing, while `work` runs, and gives what `work` gives. Not free within
  `wait`: `LockBusy`. The file stays afterwards; removing it would let two
  processes hold "the" lock. The system frees the lock if the process dies.
- **`in_temp_folder`** gives `work` the path of a new `Private` folder in
  `inside` and removes it after, when `work` fails too. Renaming it away is
  how a finished build is published. A panic or a kill leaves it behind, so
  the cache must still ignore stray ones, as it does.
- **`AlreadyExists(path)`** (EEXIST) is a new case of `FsError`.

**Why `locked` takes the work.** The plain design returns a lock that is
freed when its variable goes. Fastc promises that a handle is closed after
its last use (ADR 0042, section 4), and nothing reads a lock after taking
it: a compiler that closed it at once would keep that promise and lose the
lock. Here std holds the handle and uses it after `work`.

**What is missing for it.** A lambda's body is one expression, so longer
work is a named function, as above. And work that can't fail is refused
today ("an empty set of errors isn't supported yet"). Every use in the
commands can fail; lifting that is its own change.

## Safety

`std/process.c`, `std/fs.c` and both modules are section 8 paths of the
[security guidelines](../security-guidelines.md): each slice gets an
independent review before it merges to `main`. Reviewers are asked to break
these claims, each of which gets a test:

1. No argument, name or variable reaches a shell or is split.
2. A program in the current folder is never started by name.
3. A child holds no descriptor of its parent's but its three streams.
4. Output, time and the number of children stay within their limits, and a
   child or its descendants can't hang `run`.
5. No error or log line quotes an argument or a variable.
6. `replace`, `create`, `remove_tree` and `in_temp_folder` can't be led out
   of their folder by a link, also one changed while they run.

What stays the caller's: an argument that starts with `-` is an option to
most tools, so a name from outside goes after `--`.

`Inherited` is the one choice that can leak. It is a word a review can
search for.

### Added after a security review of this design (2027-01-02)

Rules the text above left out. They only tighten it.

- **`replace` keeps the mode** of a regular file it replaces, so a private
  file doesn't become readable by others: who may read, write and run it,
  never setuid or setgid. `access` is for a new file.
- **A cache checks the folder it is given.** `create_folders` accepts one
  that is there, whoever owns it. Before running a program from it, the
  caller checks with `fs.info` that the folder is its own and that nobody
  else may write in it, as the Rust cache does. `cached` in section 4
  leaves that out; the recipe must not.
- **`become`** closes every descriptor but the three streams, resets
  signal handling and writes out what was printed first. Claim 3 covers it.
- **A `Command` can't be printed, logged or encoded**, as its arguments and
  variables may hold secrets. Claim 5 covers this too.
- **`remove_tree` decides on the folder it opened**, not on the spelling:
  the root and the current folder or one above it are refused however they
  are written (`/.`, `//`, `a/..`).
- **`rename` replaces** a file or an empty folder that is there, as the
  system does, and renames a link itself. `locked` opens its file without
  following a link and refuses anything but a regular file;
  `create_folders` follows links in the folders that are there. Claim 6
  covers `locked` and `rename` too.
- **`write_special` follows a link**, as `/dev/stdout` is one on Linux, and
  then decides on what it opened. It opens without blocking: a named pipe
  that nobody reads is an error, not a wait. Once open, a full pipe is
  waited for; it isn't an error or a part written.

## How it is built

- C shims beside the modules, as today. Children start with `posix_spawn`,
  not `fork`: a forked copy of a program with std.par's threads may find a
  lock held for ever by a thread it doesn't have. Linux is qualified first. macOS needs its own ways to set the
  child's folder and close its files, and isn't claimed until run there.
- The public surface stays small: one record, and no handle the program
  can hold.
- Experimental at first. `AlreadyExists` breaks a `match` on `FsError` that
  lists every case without `_`, and std.fs is Preview, so that one change
  needed this ADR's approval and needs a migration note in the release.

Three slices, each with its tests, guide section, recipe and review:

1. `set_status`, `id`, `folder`, `program_path`.
2. Files and folders, `locked`, `in_temp_folder`.
3. `run`, `run_all`, `run_shown`, `become`, `find`. Recipe: a tool that
   runs `git` and reads its answer.

The ported commands then follow in order of what they need: `check` and
`fmt`, then `build` and `run`, then `test`, then packages.

## Differences from the Rust commands

ADR 0112's gate asks for the same output from both compilers. Two things
are meant to differ:

- An empty or relative entry in `PATH` no longer finds a C compiler.
- The runtime's objects are compiled as one `run_all`, each in a temporary
  folder and renamed in, without a lock on each. Two processes may compile
  the same object; its name is a hash of its inputs, so either will do.

## Evidence so far (2027-01-02)

- The signatures above and the examples, against stub modules (named
  `sys.process` and `sys.files`), pass `fastc check` and run in release and
  debug builds. No language change is needed. The stubs don't cover
  `folder`, `program_path`, `write_special`, `create_folder`,
  `remove_file` or `max` on `read`.
- A C prototype of `run` on Linux (glibc 2.39): both pipes filled with
  3 MB, 4 MB sent through `cat`, a child that ignores 4 MB of input, a
  timeout, a grandchild holding the pipes with and without a timeout,
  endless output, a child's descriptors counted, a missing program, a
  missing folder (the system's error is the same as for a missing program,
  so `folder` is checked first) and a script without `#!`. Each ended as
  section 1 says, none hung.

Not tried: macOS, `become`, `run_all`, and the files of section 4.

## Decided by the owner (2027-01-02)

Each as recommended:

1. **`environment` without a default** (recommended), or `Inherited` as the
   default, as most languages have it: shorter, and leaks by omission.
2. **`set_status` only** (recommended), or also an `exit` that ends the
   program at once.
3. **`AlreadyExists` as a case of `FsError`** (recommended), breaking
   matches that list every case, or as `Other(path, 17)`, which breaks
   nothing and reads badly.

## Not decided here

- Reading standard input piece by piece (`fastc lsp`) and embedding files
  at compile time (std's sources, the guide): ADR 0112's other two gaps,
  [ADR 0149](0149-standard-input-and-output.md) and
  [ADR 0158](0158-embedding-files.md).
- Windows. Watching files. Reading a link's target.
