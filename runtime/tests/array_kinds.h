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
