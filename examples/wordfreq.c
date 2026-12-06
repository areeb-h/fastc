/*
 * wordfreq — print the most common words in a file.
 *
 *   ./build/wordfreq [file] [top-n]
 *
 * Shows: Result + try for argument parsing and I/O, an arena for scratch
 * strings, Map for counting, Vec for sorting, owned() for cleanup, and a
 * Tracker proving nothing leaked.
 */
#include "fastc.h"

#include <errno.h>
#include <stdio.h>
#include <string.h>

typedef Map(usize) Counts;
typedef struct { Str word; usize count; } Entry;
typedef Vec(Entry) Entries;
typedef Result(usize) UsizeResult;

static const char *SAMPLE =
    "It was the best of times, it was the worst of times, it was the age of "
    "wisdom, it was the age of foolishness, it was the epoch of belief, it was "
    "the epoch of incredulity, it was the season of Light, it was the season of "
    "Darkness, it was the spring of hope, it was the winter of despair.";

static UsizeResult parse_top(const char *arg) {
    i64 n = try(UsizeResult, str_parse_i64(str_from_cstr(arg)));
    if (n <= 0) return Err(UsizeResult, ERR_INVALID, "top-n must be a positive number");
    return Ok(UsizeResult, (usize)n);
}

static Status read_file(StrBuf *out, const char *path) {
    FILE *f = fopen(path, "rb");
    if (!f) return Err(Status, ERR_IO, strerror(errno));
    char chunk[4096];
    usize n;
    while ((n = fread(chunk, 1, sizeof chunk, f)) > 0) strbuf_append(out, (Str){ chunk, n });
    bool failed = ferror(f);
    fclose(f);
    if (failed) return Err(Status, ERR_IO, "read error");
    return SUCCESS;
}

static bool is_word_char(char c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '\'';
}

static Str strip_punctuation(Str w) {
    while (w.len && !is_word_char(w.ptr[0])) w = slice_from(w, 1);
    while (w.len && !is_word_char(w.ptr[w.len - 1])) w = slice(w, 0, w.len - 1);
    return w;
}

static int by_count_then_word(const void *a, const void *b) {
    const Entry *x = a, *y = b;
    if (x->count != y->count) return x->count < y->count ? 1 : -1;
    return str_cmp(x->word, y->word);
}

static int run(Allocator al, int argc, char **argv) {
    usize top = 10;
    if (argc > 2) {
        UsizeResult r = parse_top(argv[2]);
        if (is_err(r)) {
            fprintf(stderr, "bad top-n '%s': %s\n", argv[2], r.err.msg);
            return 2;
        }
        top = r.value;
    }

    owned(strbuf) StrBuf text = strbuf_new(al);
    if (argc > 1) {
        Status st = read_file(&text, argv[1]);
        if (is_err(st)) {
            fprintf(stderr, "%s: %s\n", argv[1], st.err.msg);
            return 1; /* text is still freed */
        }
    } else {
        strbuf_append(&text, str_from_cstr(SAMPLE));
    }

    owned(arena) Arena scratch = arena_new(al);
    owned(map) Counts counts = map_new(al);

    Str rest = strbuf_str(&text), word;
    while (str_next_word(&rest, &word)) {
        word = strip_punctuation(word);
        if (word.len == 0) continue;
        ArenaMark mark = arena_mark(&scratch);
        Str lower = str_lower(arena_allocator(&scratch), word);
        (*map_entry(&counts, lower))++; /* the map keeps its own copy of the key */
        arena_rewind(&scratch, mark);
    }

    owned(vec) Entries entries = vec_new(al);
    for_map(i, counts) vec_push(&entries, (Entry){ counts.keys[i], counts.vals[i] });
    vec_sort(&entries, by_count_then_word);

    printf("%zu distinct words\n", entries.len);
    for_range(i, 0, min(top, entries.len)) {
        Entry e = at(entries, i);
        printf("%6zu  " STR_FMT "\n", e.count, STR_ARG(e.word));
    }
    return 0;
}

int main(int argc, char **argv) {
    Tracker tracker = tracker_new(heap);
    int code = run(tracker_allocator(&tracker), argc, argv);
    return tracker_report(&tracker) ? code : 3;
}
