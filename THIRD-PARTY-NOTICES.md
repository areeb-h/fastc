# Software from others inside Z27

Z27 itself (called Fastc before 0.4.0) is under
[Apache-2.0 with the Runtime Library Exception](LICENSE). This page is about
everything else that is inside a release. The Docker build image holds more:
[its own list](docker/README.md#licences).

## Inside the compiler

| Part | Licence | Used as |
| --- | --- | --- |
| Rust standard library | Apache-2.0 OR MIT, and Unicode-3.0 for its tables | Apache-2.0 |
| compiler-builtins, with parts of LLVM's compiler-rt and of libm | MIT AND Apache-2.0 WITH LLVM-exception | Both: [its licences](licenses/compiler-builtins.txt) |
| addr2line, gimli, hashbrown, libc, object, rustc-demangle | Apache-2.0 OR MIT | Apache-2.0 |
| miniz_oxide | MIT OR Zlib OR Apache-2.0 | Apache-2.0 |
| adler2 | 0BSD OR MIT OR Apache-2.0 | 0BSD |
| memchr | Unlicense OR MIT | Unlicense |
| SQLite, which checks `sql` queries while compiling | Public domain | |
| Start-up code of GCC and the C library | GPL-3.0-or-later WITH GCC-exception-3.1; LGPL-2.1-or-later with its own exception | Their exceptions, which allow it in any program |
| Unicode character data 15.1.0, the tables of `upper()` and `lower()` | Unicode-3.0 | Below |

The second to sixth rows come with the Rust standard library. Apache-2.0's
text is the first part of [LICENSE](LICENSE).

## Inside the programs you compile

- **Z27's runtime and standard library.** The Runtime Library Exception
  lets you pass them on inside your program without any attribution.
- **Unicode's tables,** in a program that changes the case of text. They are
  under the Unicode licence below, which asks for its notice to be with the
  program or its documentation.
- **System libraries** (the C library, SQLite, libpq, OpenSSL and others) are
  used only by programs that need them, from the system they run on. They
  aren't inside the program, unless you link them in yourself.

## Unicode licence

```text
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2024 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.
```
