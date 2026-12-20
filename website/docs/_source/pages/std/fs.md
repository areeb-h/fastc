Read and write whole files, and ask what is at a path. Every call that touches the file system can fail with `FsError`, which names the path and the system's reason, so a missing file is an ordinary value to `match` on, not a crash.

- `read_text` and `write_text` for UTF-8 text; `read` and `write` for bytes. `write` creates or empties the file.
- `entry`, `link_entry`, `exists` and `canonical` say what a path names and resolve it.
- Not yet: listing or making folders, metadata and streaming. It is Preview and qualified on Linux.
