# The runtime is compiled by `fastc` itself (sources are embedded in the
# binary). This Makefile only runs the runtime's unit tests.
CC    ?= cc
WARN  := -std=gnu11 -Wall -Wextra -Werror
SAN   := -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer
SRC   := $(wildcard src/*.c)
DEPS  := tests/test_main.c $(wildcard tests/*.h) $(SRC) $(wildcard src/*.h) $(wildcard include/fastc/*.h)

.PHONY: test check check-debug metrics clean

test: build/test build/test-scalar build/crypto-cleanup
	./build/test
	./build/test-scalar
	./build/crypto-cleanup

# The byte loops that targets without SSE2 or NEON use.
build/test-scalar: $(DEPS) | build
	$(CC) -Iinclude $(WARN) -O2 -g -DFC_JSON_SCALAR tests/test_main.c $(SRC) -lm -o $@

# The same tests under AddressSanitizer + UBSan.
check: build/test-san build/crypto-cleanup-san
	./build/test-san
	./build/crypto-cleanup-san

build/crypto-cleanup: tests/crypto_cleanup.c ../std/crypto.c | build
	$(CC) $(WARN) -O3 $< -o $@

build/crypto-cleanup-san: tests/crypto_cleanup.c ../std/crypto.c | build
	$(CC) $(WARN) -O1 -g $(SAN) $< -o $@

# Also exercise the ownership and layout assertions used by fastc --debug.
check-debug: build/test-debug-san
	./build/test-debug-san

build/test: $(DEPS) | build
	$(CC) -Iinclude $(WARN) -O2 -g tests/test_main.c $(SRC) -lm -o $@

build/test-san: $(DEPS) | build
	$(CC) -Iinclude $(WARN) -O1 -g $(SAN) tests/test_main.c $(SRC) -lm -o $@

build/test-debug-san: $(DEPS) | build
	$(CC) -Iinclude $(WARN) -O1 -g -DFC_DEBUG $(SAN) tests/test_main.c $(SRC) -lm -o $@

build:
	mkdir -p $@

clean:
	rm -rf build

metrics: build/test-metrics
	./build/test-metrics

build/test-metrics: $(DEPS) | build
	$(CC) -Iinclude $(WARN) -O2 -g -DFC_RESOURCE_METRICS tests/test_main.c $(SRC) -lm -o $@
