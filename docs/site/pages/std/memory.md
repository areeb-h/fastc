Owned blocks of bytes that the program allocates and frees itself, with no reference counting. The checker refuses any path that leaks a block, uses it after it is freed or handed on, or frees it twice. Also the byte size of a record with a layout.

Most programs never need it; see [Blocks, layouts and bytes](../language/systems.html).
