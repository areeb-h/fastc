CC      ?= cc
CFLAGS  ?= -O2 -g
WARN    := -std=gnu11 -Wall -Wextra -Werror
CPPFLAGS := -Iinclude
SAN     := -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer

SRC     := $(wildcard src/*.c)
HDR     := include/fastc.h $(wildcard include/fastc/*.h)
OBJ     := $(SRC:src/%.c=build/obj/%.o)
LIB     := build/libfastc.a

.PHONY: all lib test check examples clean

all: lib test examples

lib: $(LIB)

build/obj/%.o: src/%.c $(HDR) | build/obj
	$(CC) $(CPPFLAGS) $(WARN) $(CFLAGS) -c $< -o $@

$(LIB): $(OBJ)
	ar rcs $@ $^

build/obj:
	mkdir -p $@

build/test: tests/test_main.c $(LIB)
	$(CC) $(CPPFLAGS) $(WARN) $(CFLAGS) $< $(LIB) -o $@

build/wordfreq: examples/wordfreq.c $(LIB)
	$(CC) $(CPPFLAGS) $(WARN) $(CFLAGS) $< $(LIB) -o $@

examples: build/wordfreq

test: build/test
	./build/test

# Tests built from source with AddressSanitizer + UBSan.
check: | build/obj
	$(CC) $(CPPFLAGS) $(WARN) -O1 -g $(SAN) tests/test_main.c $(SRC) -o build/test-san
	./build/test-san

clean:
	rm -rf build
