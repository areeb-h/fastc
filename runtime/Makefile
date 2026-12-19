# The runtime is compiled by `fastc` itself (sources are embedded in the
# binary). This Makefile only runs the runtime's unit tests.
CC    ?= cc
WARN  := -std=gnu11 -Wall -Wextra -Werror
SAN   := -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer
SRC   := $(wildcard src/*.c)
DEPS  := tests/test_main.c $(wildcard tests/*.h) $(SRC) $(wildcard src/*.h) $(wildcard include/fastc/*.h)

.PHONY: test check check-debug metrics clean par-check par-tsan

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

# std.par's pool (ADR 0117): the runtime as the driver compiles it for a
# program that imports std.par (fastc/par_hooks.h first in every file,
# src/rt.c through tests/par_rt.c), at several thread counts, under
# AddressSanitizer + UBSan with the debug runtime; then ThreadSanitizer,
# which must find nothing in the pool and must report the deliberate race.
PAR_THREADS ?= 1 2 3 8
PAR   := -include fastc/par_hooks.h -pthread
PAR_SRC := $(filter-out src/rt.c,$(SRC)) tests/par_rt.c
TSAN  := -fsanitize=thread -fno-omit-frame-pointer

par-check: build/par-pool build/par-pool-san
	for t in $(PAR_THREADS); do FASTC_THREADS=$$t ./build/par-pool && FASTC_THREADS=$$t ./build/par-pool-san || exit 1; done

par-tsan: build/par-pool-tsan build/par-race-tsan
	for t in $(PAR_THREADS); do FASTC_THREADS=$$t TSAN_OPTIONS=halt_on_error=1 ./build/par-pool-tsan || exit 1; done
	if FASTC_THREADS=4 TSAN_OPTIONS=exitcode=66 ./build/par-race-tsan > build/par-race.log 2>&1; then \
		echo "par-tsan: ThreadSanitizer missed the deliberate race"; exit 1; fi
	grep -q "data race" build/par-race.log
	@echo "par-tsan: the deliberate race was reported"

build/par-pool: tests/par_pool.c tests/par_rt.c $(DEPS) | build
	$(CC) -Iinclude $(WARN) -O2 -g $(PAR) tests/par_pool.c $(PAR_SRC) -lm -o $@

build/par-pool-san: tests/par_pool.c tests/par_rt.c $(DEPS) | build
	$(CC) -Iinclude $(WARN) -O1 -g -DFC_DEBUG $(SAN) $(PAR) tests/par_pool.c $(PAR_SRC) -lm -o $@

build/par-pool-tsan: tests/par_pool.c tests/par_rt.c $(DEPS) | build
	$(CC) -Iinclude $(WARN) -O1 -g $(TSAN) $(PAR) tests/par_pool.c $(PAR_SRC) -lm -o $@

build/par-race-tsan: tests/par_race.c tests/par_rt.c $(DEPS) | build
	$(CC) -Iinclude $(WARN) -O1 -g $(TSAN) $(PAR) tests/par_race.c $(PAR_SRC) -lm -o $@
