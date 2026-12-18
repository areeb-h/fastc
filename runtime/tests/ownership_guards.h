/* Internal runtime contracts. Use isolated headers at the boundaries, so
 * the tests never need a freed pointer or a large allocation. */
static void test_reference_counts(void) {
    FcStr s = { .h = { INT64_MAX - 1 } };
    FcArr a = { .h = { INT64_MAX - 1 } };
    FcMap m = { .h = { INT64_MAX - 1 } };
    FcHandle h = { .h = { INT64_MAX - 1 } };
    CHECK(fc_str_retain(&s) == &s && s.h.rc == INT64_MAX);
    CHECK(fc_arr_retain(&a) == &a && a.h.rc == INT64_MAX);
    CHECK(fc_map_retain(&m) == &m && m.h.rc == INT64_MAX);
    CHECK(fc_handle_retain(&h) == &h && h.h.rc == INT64_MAX);
    EXPECT_PANIC(fc_str_retain(&s));
    EXPECT_PANIC(fc_arr_retain(&a));
    EXPECT_PANIC(fc_map_retain(&m));
    EXPECT_PANIC(fc_handle_retain(&h));
    fc_str_release(&s);
    fc_arr_release(&a);
    fc_map_release(&m);
    fc_handle_release(&h);
    CHECK(s.h.rc == INT64_MAX - 1 && a.h.rc == s.h.rc && m.h.rc == s.h.rc && h.h.rc == s.h.rc);

    s.h.rc = a.h.rc = m.h.rc = h.h.rc = 0;
    EXPECT_PANIC(fc_str_retain(&s));
    EXPECT_PANIC(fc_arr_retain(&a));
    EXPECT_PANIC(fc_map_retain(&m));
    EXPECT_PANIC(fc_handle_retain(&h));
    EXPECT_PANIC(fc_str_release(&s));
    EXPECT_PANIC(fc_arr_release(&a));
    EXPECT_PANIC(fc_map_release(&m));
    EXPECT_PANIC(fc_handle_release(&h));
    EXPECT_PANIC(FcMap *slot = &m; fc_map_unique(&slot));
    a.h.rc = h.h.rc = -1;
    EXPECT_PANIC(fc_arr_retain(&a));
    EXPECT_PANIC(fc_handle_release(&h));

    FcStrX literal = FC_STR_FIXED(1, "x", NULL);
    FcMap empty = FC_MAP_EMPTY(&fc_t_int, &fc_t_str);
    fc_str_release(fc_str_retain(&literal.s));
    fc_map_release(fc_map_retain(&empty));
    CHECK(literal.s.h.rc == -1 && empty.h.rc == -1);
    fc_str_release(NULL);
    fc_arr_release(NULL);
    fc_map_release(NULL);
    fc_handle_release(NULL);
}

static void test_variant_tags(void) {
    Note last = { .tag = 2 };
    CHECK(fc_sum_tag(&note_t, &last) == 2);
    Note past = { .tag = 3 };
    EXPECT_PANIC((void)fc_sum_tag(&note_t, &past));
    past.tag = UINT32_MAX;
    EXPECT_PANIC((void)fc_sum_tag(&note_t, &past));
    FcType opt = { .kind = FC_T_SUM, .niche = true, .nvariants = 2 };
    void *p = NULL;
    CHECK(fc_sum_tag(&opt, &p) == 0);
    p = &last;
    CHECK(fc_sum_tag(&opt, &p) == 1);
}

static void test_scratch_contract(void) {
    usize mark = fc_scratch_mark();
    i64 x = 1;
    f64 y = 2;
    fc_scratch_push(&fc_t_int, &x);
    /* Equal element sizes alone do not establish type identity. */
    EXPECT_PANIC(fc_scratch_push(&fc_t_float, &y));
    EXPECT_PANIC((void)fc_scratch_take(&fc_t_float, mark));
    EXPECT_PANIC(fc_scratch_unwind(mark + 2));
    for (int i = 0; i < 8192; i++) fc_scratch_push(&fc_t_int, &x);
    EXPECT_PANIC(fc_scratch_push(&fc_t_float, &y));
    EXPECT_PANIC((void)fc_scratch_take(&fc_t_float, mark));
    FcArr *a = fc_scratch_take(&fc_t_int, mark);
    CHECK(a->len == 8193 && ((i64 *)a->data)[8192] == 1);
    fc_arr_release(a);
}

/* Cancelling a nested decoder must not need another allocation to
 * discard its work. Include an empty frame, a spill and an owned record. */
static void test_scratch_cancel(void) {
    FcAlloc saved = fc_rt_al;
    FcTracker t = { .parent = fc_heap };
    fc_rt_al = fc_tracker_alloc(&t);
    FcStr *root = fc_str_new("kept", 4);
    usize outer = fc_scratch_mark();
    fc_scratch_push(&fc_t_str, &root);
    usize depth = fc_scratch_depth();
    fc_scratch_mark();
    for (int i = 0; i < 9000; i++) {
        FcStr *s = fc_str_retain(root);
        fc_scratch_push(&fc_t_str, &s);
    }
    fc_scratch_mark();
    Note note = { .tag = 0, .u.plain.text = fc_str_retain(root) };
    fc_scratch_push(&note_t, &note);
    fc_scratch_mark();
    fc_scratch_push(&scratch_empty_rec, NULL);
    fc_scratch_mark();
    CHECK(root->h.rc == 9002);
    usize before = t.total_allocs;
    fc_scratch_unwind(depth);
    CHECK(t.total_allocs == before && t.live_count == 1);
    CHECK(fc_scratch_depth() == depth && root->h.rc == 1);
    FcArr *kept = fc_scratch_take(&fc_t_str, outer);
    CHECK(kept->len == 1 && *(FcStr **)kept->data == root);
    fc_arr_release(kept);
    CHECK(!t.live_count && !t.live_bytes && fc_scratch_depth() == outer);
    fc_rt_al = saved;
}
