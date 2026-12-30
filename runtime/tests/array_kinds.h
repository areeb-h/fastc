/* Included by test_main.c: array headers and kinds (ADR 0080, L2). */

/* A 40-byte header for every array, the larger FcArrX only for slices and
 * for arrays whose inline elements outgrew their room. The tracker checks
 * the size of every free and resize, so an array taken for the wrong kind
 * fails, and live_bytes shows each block exactly. */
_Static_assert(sizeof(FcArr) == 40, "an array header is 40 bytes");
_Static_assert(sizeof(FcArrX) == 56, "an extended array header is 56 bytes");
_Static_assert(offsetof(FcArrX, a) == 0, "an FcArrX starts with its FcArr");
static const FcType arr_kind_bytes = { .kind = FC_T_FIXED, .size = 1 };
static void test_array_kinds(void) {
    FcAlloc saved = fc_rt_al;
    FcTracker local = { .parent = fc_heap };
    fc_rt_al = fc_tracker_alloc(&local);

    /* Small: elements inline, at least 16 bytes of room. */
    FcArr *a = fc_arr_new(&fc_t_int, 1);
    CHECK(fc_arr_inline(a) && !fc_arr_ext(a) && fc_arr_et(a) == &fc_t_int && !fc_arr_owner(a));
    CHECK(a->data == (void *)(a + 1) && a->cap == 2 && a->len == 0);
    CHECK(local.live_bytes == sizeof(FcArr) + 16 && local.live_count == 1);
    for (i64 i = 0; i < 2; i++) fc_arr_push(&a, &i); /* fits: stays inline */
    CHECK(fc_arr_inline(a) && a->len == 2 && local.live_count == 1);

    /* Outgrowing the room: the elements move to a block of their own and
     * the room they leave holds the FcArrX fields. The header stays put. */
    const FcArr *was = a;
    for (i64 i = 2; i < 40; i++) fc_arr_push(&a, &i);
    CHECK(a == was && fc_arr_ext(a) && !fc_arr_inline(a) && !fc_arr_owner(a));
    CHECK(fc_arr_et(a) == &fc_t_int && ((FcArrX *)a)->room == 16);
    CHECK(a->data != (void *)(a + 1) && a->len == 40 && local.live_count == 2);
    CHECK(local.live_bytes == sizeof(FcArr) + 16 + a->cap * sizeof(i64));
    i64 sum = 0;
    for (usize i = 0; i < a->len; i++) sum += ((i64 *)a->data)[i];
    CHECK(sum == 39 * 40 / 2);

    /* A byte array's room is rounded up to 16 elements, an odd-sized
     * element's to whole elements of at least 16 bytes. */
    FcArr *b = fc_arr_new(&arr_kind_bytes, 3);
    CHECK(fc_arr_inline(b) && b->cap == 16);
    fc_arr_release(b);
    FcArr *e = fc_arr_new(&fc_t_int, 0);
    CHECK(!fc_arr_inline(e) && !fc_arr_ext(e) && !e->data && e->cap == 0);
    fc_arr_release(e);

    /* Large: a block of its own from the start, a plain 40-byte header. */
    usize before = local.live_bytes;
    FcArr *g = fc_arr_new(&fc_t_int, 200);
    CHECK(!fc_arr_inline(g) && !fc_arr_ext(g) && local.live_count == 4);
    CHECK(local.live_bytes == before + sizeof(FcArr) + 200 * sizeof(i64));
    for (i64 i = 0; i < 300; i++) fc_arr_push(&g, &i); /* grows its block */
    CHECK(!fc_arr_ext(g) && g->len == 300 && ((i64 *)g->data)[299] == 299);

    /* A slice of 64 bytes or more: an FcArrX with no room, keeping its root. */
    FcArr *v = fc_arr_slice(a, 4, 36, FC_LOC);
    CHECK(fc_arr_ext(v) && fc_arr_is_slice(v) && fc_arr_owner(v) == a && ((FcArrX *)v)->room == 0);
    CHECK(fc_arr_et(v) == &fc_t_int && v->len == 32 && ((i64 *)v->data)[0] == 4 && a->h.rc == 2);
    FcArr *w = fc_arr_slice(v, 8, 24, FC_LOC); /* a slice of a slice: same root */
    CHECK(fc_arr_owner(w) == a && ((i64 *)w->data)[0] == 12 && a->h.rc == 3);
    fc_arr_release(a);
    fc_arr_release(v);
    CHECK(((i64 *)w->data)[15] == 27); /* the root lives on through w */
    fc_arr_push(&w, &sum); /* copy-on-write: a plain array of its own */
    CHECK(!fc_arr_is_slice(w) && w->len == 17 && ((i64 *)w->data)[16] == sum);
    fc_arr_release(w); /* the copy, and with it the last of a */
    fc_arr_release(g);
    CHECK(local.live_bytes == 0 && local.live_count == 0);

    /* In a region, where frees do nothing: kinds don't depend on where the
     * bump allocator puts the element block. */
    fc_rt_al = fc_heap;
    FcRegion r;
    fc_region_enter(&r);
    FcArr *h = fc_arr_new(&fc_t_int, 0);
    for (i64 i = 0; i < 9; i++) fc_arr_push(&h, &i);
    CHECK(!fc_arr_inline(h) && !fc_arr_ext(h) && ((i64 *)h->data)[8] == 8);
    FcArr *k = fc_arr_new(&fc_t_int, 2);
    for (i64 i = 0; i < 9; i++) fc_arr_push(&k, &i);
    CHECK(fc_arr_ext(k) && ((FcArrX *)k)->room == 16 && ((i64 *)k->data)[8] == 8);
    fc_arr_release(h);
    fc_arr_release(k);
    fc_region_leave(&r);
    fc_rt_al = saved;
}

/* ADR 0080, L3: the decoder's scratch stack. Nested arrays open frames
 * above their parent's elements and are taken first; each take makes an
 * array of exactly its count, moving the elements (no retains), and a
 * take that is dropped releases them. Past 64 KiB an array spills into
 * an ordinary array that doubles. */
static const FcType scratch_empty_rec = { .kind = FC_T_REC, .name = "E", .size = 0 };
static void test_scratch_stack(void) {
    FcAlloc saved = fc_rt_al;
    FcTracker local = { .parent = fc_heap };
    fc_rt_al = fc_tracker_alloc(&local);

    usize outer = fc_scratch_mark();
    for (i64 i = 0; i < 3; i++) fc_scratch_push(&fc_t_int, &i);
    usize inner = fc_scratch_mark(); /* a nested array, above the three */
    CHECK(inner == outer + 1);
    for (i64 i = 10; i < 15; i++) fc_scratch_push(&fc_t_int, &i);
    FcArr *in = fc_scratch_take(&fc_t_int, inner);
    CHECK(in->len == 5 && in->cap == 5 && fc_arr_inline(in) && ((i64 *)in->data)[4] == 14);
    i64 three = 3;
    fc_scratch_push(&fc_t_int, &three); /* the parent goes on after it */
    FcArr *out = fc_scratch_take(&fc_t_int, outer);
    CHECK(out->len == 4 && out->cap == 4 && ((i64 *)out->data)[2] == 2 && ((i64 *)out->data)[3] == 3);
    CHECK(local.live_count == 2 && local.live_bytes == 2 * sizeof(FcArr) + 9 * sizeof(i64));
    fc_arr_release(in);
    fc_arr_release(out);

    /* Elements that end between two words: the next still follows them
     * when an array opened above them is closed, taken or unwound. */
    static const FcType *const narrow[] = { &fc_t_byte, &fc_t_i32 };
    for (usize k = 0; k < 2; k++) {
        usize es = fc_type_size(narrow[k]);
        usize bytes = fc_scratch_mark();
        for (i64 i = 1; i <= 3; i++) {
            fc_scratch_push(narrow[k], &i);
            usize above = fc_scratch_mark();
            fc_scratch_push(&fc_t_int, &i);
            if (i == 2) fc_scratch_unwind(above);
            else fc_arr_release(fc_scratch_take(&fc_t_int, above));
        }
        FcArr *kept = fc_scratch_take(narrow[k], bytes);
        CHECK(kept->len == 3);
        for (usize i = 0; i < 3; i++) CHECK(((unsigned char *)kept->data)[i * es] == i + 1);
        fc_arr_release(kept);
    }

    /* Strings move in and out: no retain, and a dropped take frees them. */
    usize m = fc_scratch_mark();
    for (int i = 0; i < 3; i++) {
        FcStr *s = fc_str_new("word", 4);
        fc_scratch_push(&fc_t_str, &s);
    }
    FcArr *words = fc_scratch_take(&fc_t_str, m);
    FcStr *w0 = ((FcStr **)words->data)[0];
    CHECK(words->len == 3 && w0->h.rc == 1 && w0->len == 4);
    fc_arr_release(words);
    m = fc_scratch_mark();
    FcStr *gone = fc_str_new("gone", 4);
    fc_scratch_push(&fc_t_str, &gone);
    fc_arr_release(fc_scratch_take(&fc_t_str, m)); /* a miss partway */
    CHECK(local.live_bytes == 0 && local.live_count == 0);

    /* Nothing pushed: an empty array. */
    FcArr *none = fc_scratch_take(&fc_t_int, fc_scratch_mark());
    CHECK(none->len == 0 && !none->data);
    fc_arr_release(none);

    /* Past 64 KiB of elements an array spills: they move to an array with
     * room for twice as many, which doubles from there, while a nested
     * array still uses the stack and the parent goes on in its spill. */
    m = fc_scratch_mark();
    for (i64 i = 0; i < 8192; i++) fc_scratch_push(&fc_t_int, &i); /* exactly 64 KiB: still on the stack */
    CHECK(local.live_count == 0);
    i64 next = 8192;
    fc_scratch_push(&fc_t_int, &next); /* spills */
    CHECK(local.live_count == 2 && local.live_bytes == sizeof(FcArr) + 2 * 8193 * sizeof(i64)); /* header and block */
    usize nested = fc_scratch_mark();
    FcStr *n0 = fc_str_new("nested", 6);
    fc_scratch_push(&fc_t_str, &n0);
    FcArr *na = fc_scratch_take(&fc_t_str, nested);
    CHECK(na->len == 1 && fc_arr_inline(na));
    fc_arr_release(na);
    for (i64 i = 8193; i < 200000; i++) fc_scratch_push(&fc_t_int, &i);
    FcArr *big = fc_scratch_take(&fc_t_int, m);
    CHECK(big->len == 200000 && big->cap >= 200000 && !fc_arr_inline(big));
    CHECK(((i64 *)big->data)[0] == 0 && ((i64 *)big->data)[8192] == 8192 && ((i64 *)big->data)[199999] == 199999);
    fc_arr_release(big);

    /* A spilled array of strings, dropped after a miss, frees them all. */
    m = fc_scratch_mark();
    for (int i = 0; i < 9000; i++) {
        FcStr *s = fc_str_new("s", 1);
        fc_scratch_push(&fc_t_str, &s);
    }
    fc_arr_release(fc_scratch_take(&fc_t_str, m));

    /* Zero-sized elements are counted too. */
    m = fc_scratch_mark();
    for (int i = 0; i < 7; i++) fc_scratch_push(&scratch_empty_rec, NULL);
    FcArr *zs = fc_scratch_take(&scratch_empty_rec, m);
    CHECK(zs->len == 7);
    fc_arr_release(zs);
    CHECK(local.live_bytes == 0 && local.live_count == 0);
    fc_rt_al = saved;
}
