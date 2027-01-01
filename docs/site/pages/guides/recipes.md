---
title: Recipes
description: Every application recipe embedded in the compiler, checked when these pages are built, with what it does and how to start from one.
status: cmd:agent
---
The compiler carries complete, tested programs. Start from the closest one:

```sh
$ fastc agent recipes                 # the list, with what each prints
$ fastc agent recipe route_tests > app.fc
$ fastc test app.fc
```

Every recipe is checked, run and tested when the compiler is built, and checked again when these pages are built.
