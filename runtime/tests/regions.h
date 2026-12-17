/* Included by test_main.c: program-allocated blocks and regions. */

/* ADR 0067 O5: a region bump-allocates in chunks from the root, returns
 * blocks it didn't allocate to the parent, takes large blocks whole, and
 * under a tracker gives every block its own allocation, all freed when
 * the region is left. */
static void test_blocks(void) {
    FcBlock b = fc_block_alloc(sizeof(i64), 5, FC_LOC);
    CHECK(b.len == 5 && b.ptr);
    i64 *v = b.ptr;
    CHECK(v[0] == 0 && v[4] == 0);
    v[fc_block_idx(b, 3, false, FC_LOC)] = 42;
    FcArr *a = fc_block_to_array(&fc_t_int, b);
    CHECK(a->len == 5 && ((i64 *)a->data)[3] == 42 && a->h.rc == 1);
    fc_arr_release(a);
    fc_block_free(b, sizeof(i64), FC_LOC);
    FcBlock empty = fc_block_alloc(1, 0, FC_LOC);
    CHECK(empty.len == 0 && !empty.ptr);
    fc_block_free(empty, 1, FC_LOC);
}

/* A failed resize must keep the old entry, including its recorded size.
 * The tracker moves a successful resize and accounts for the table too. */
static void test_region_resize_failure(void) {
    FaultAlloc f = { 0 };
    FcTracker t = { .parent = { fault_alloc, &f } };
    FcRegion r;
    FcAlloc a = fc_region_alloc(&r, fc_tracker_alloc(&t));
    unsigned char *p = fc_alloc(a, 16);
    p[0] = 42;
    usize live = t.live_bytes;
    CHECK(t.live_count == 2 && live > 16);
    f.fail_at = f.calls + 1;
    CHECK(a.fn(a.ctx, p, 16, 48) == NULL);
    CHECK(p[0] == 42 && t.live_count == 2 && t.live_bytes == live);
    EXPECT_PANIC(fc_free(a, p, 48));
    p = fc_realloc(a, p, 16, 48);
    CHECK(p[0] == 42 && p[47] == 0 && t.live_bytes == live + 32);
    EXPECT_PANIC(fc_free(a, p, 16));
    fc_free(a, p, 48);
    CHECK(t.live_count == 2);
    fc_region_free(&r);
    CHECK(t.live_count == 0 && t.live_bytes == 0);
}

static void test_regions(void) {
    test_region_resize_failure();
    FcAlloc saved = fc_rt_al;
    fc_rt_al = fc_heap;
    char *outer = fc_alloc(fc_rt_al, 32);
    FcRegion r;
    fc_region_enter(&r);
    CHECK(!r.each && fc_rt_al.ctx == &r);
    char *a = fc_alloc(fc_rt_al, 10), *b = fc_alloc(fc_rt_al, 10);
    CHECK(b == a + 16 && r.chunk_count == 1);
    EXPECT_PANIC(fc_free(fc_rt_al, b + 1, 9));
    EXPECT_PANIC(fc_free(fc_rt_al, b, SIZE_MAX));
    char *grown = fc_realloc(fc_rt_al, b, 10, 40);
    CHECK(grown == b && grown[39] == 0);
    memcpy(a, "abcdefghij", 10);
    char *moved = fc_realloc(fc_rt_al, a, 10, 60);
    CHECK(moved != a && memcmp(moved, "abcdefghij", 10) == 0);
    fc_free(fc_rt_al, moved, 60);
    const usize large = (1 << 20) / 4 + 1;
    char *big = fc_alloc(fc_rt_al, large);
    CHECK(r.taken_used == 1 && r.chunk_count == 1);
    big[large - 1] = 1;
    EXPECT_PANIC((void)fc_realloc(fc_rt_al, big, large - 1, large + 1));
    for (int i = 0; i < 300; i++) CHECK(fc_alloc(fc_rt_al, 100) != NULL);
    CHECK(r.chunk_count > 1);
    fc_free(fc_rt_al, outer, 32);
    FcRegion inner;
    fc_region_enter(&inner);
    CHECK(inner.root.fn == fc_heap.fn && inner.parent.ctx == &r);
    char *in = fc_alloc(fc_rt_al, 8);
    CHECK(in != NULL);
    /* A request delegated to the outer region still checks its metadata. */
    EXPECT_PANIC(fc_free(fc_rt_al, big, large + 1));
    big = fc_realloc(fc_rt_al, big, large, large + 1);
    fc_region_leave(&inner);
    CHECK(fc_rt_al.ctx == &r);
    CHECK(big[large - 1] == 1 && big[large] == 0);
    fc_free(fc_rt_al, big, large + 1);
    fc_region_leave(&r);
    CHECK(fc_rt_al.fn == fc_heap.fn);
    FcTracker t = { .parent = fc_heap };
    fc_rt_al = fc_tracker_alloc(&t);
    FcRegion each;
    fc_region_enter(&each);
    CHECK(each.each);
    void *first = fc_alloc(fc_rt_al, 24);
    for (int i = 1; i < 100; i++) CHECK(fc_alloc(fc_rt_al, 24) != NULL);
    CHECK(each.taken_cap >= 200);
    EXPECT_PANIC(fc_free(fc_rt_al, first, 23));
    fc_free(fc_rt_al, first, 24);
    void *p = fc_alloc(fc_rt_al, 16);
    p = fc_realloc(fc_rt_al, p, 16, 48);
    fc_free(fc_rt_al, p, 48);
    CHECK(t.live_count > 100);
    fc_region_leave(&each);
    CHECK(t.live_count == 0 && fc_tracker_report(&t));
    fc_rt_al = saved;
}
