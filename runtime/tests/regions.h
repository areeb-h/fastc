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

static void test_regions(void) {
    FcAlloc saved = fc_rt_al;
    fc_rt_al = fc_heap;
    char *outer = fc_alloc(fc_rt_al, 32);
    FcRegion r;
    fc_region_enter(&r);
    CHECK(!r.each && fc_rt_al.ctx == &r);
    char *a = fc_alloc(fc_rt_al, 10), *b = fc_alloc(fc_rt_al, 10);
    CHECK(b == a + 16 && r.chunk_count == 1);
    char *grown = fc_realloc(fc_rt_al, b, 10, 40);
    CHECK(grown == b && grown[39] == 0);
    memcpy(a, "abcdefghij", 10);
    char *moved = fc_realloc(fc_rt_al, a, 10, 60);
    CHECK(moved != a && memcmp(moved, "abcdefghij", 10) == 0);
    fc_free(fc_rt_al, moved, 60);
    char *big = fc_alloc(fc_rt_al, (1 << 20) / 4 + 1);
    CHECK(r.taken_used == 1 && r.chunk_count == 1);
    big[(1 << 20) / 4] = 1;
    for (int i = 0; i < 300; i++) CHECK(fc_alloc(fc_rt_al, 100) != NULL);
    CHECK(r.chunk_count > 1);
    fc_free(fc_rt_al, outer, 32);
    FcRegion inner;
    fc_region_enter(&inner);
    CHECK(inner.root.fn == fc_heap.fn && inner.parent.ctx == &r);
    char *in = fc_alloc(fc_rt_al, 8);
    CHECK(in != NULL);
    fc_region_leave(&inner);
    CHECK(fc_rt_al.ctx == &r);
    fc_region_leave(&r);
    CHECK(fc_rt_al.fn == fc_heap.fn);
    FcTracker t = { .parent = fc_heap };
    fc_rt_al = fc_tracker_alloc(&t);
    FcRegion each;
    fc_region_enter(&each);
    CHECK(each.each);
    for (int i = 0; i < 100; i++) CHECK(fc_alloc(fc_rt_al, 24) != NULL);
    void *p = fc_alloc(fc_rt_al, 16);
    p = fc_realloc(fc_rt_al, p, 16, 48);
    fc_free(fc_rt_al, p, 48);
    CHECK(t.live_count > 100);
    fc_region_leave(&each);
    CHECK(t.live_count == 0 && fc_tracker_report(&t));
    fc_rt_al = saved;
}
