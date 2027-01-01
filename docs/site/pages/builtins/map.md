---
title: Maps
description: Methods on maps {K: V}, in insertion order.
---
A map `{K: V}` keeps insertion order. `m[k]` panics on a missing key; `m.get(k)` gives `V?`. The signatures below are for a `{str: int}` map; other key and value types follow the same pattern. See [Arrays, maps and tuples](../language/collections.html#maps).

@example collections/maps.fc run
