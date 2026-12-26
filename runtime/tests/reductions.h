/* Exercise successful execution and every conservative fallback without
 * depending on the HIR matcher or the generated C. */
static void test_pair_distance(void) {
    FcArr *a = fc_arr_new(&fc_t_int, 100);
    i64 expected = -123;
    for (i64 i = 0; i < 100; i++) {
        i64 x = i % 17 - 8;
        FC_ARR_PUSH(&a, i64, x);
        for (i64 j = 0; j < i; j++) {
            i64 d = x - (j % 17 - 8);
            expected += d < 0 ? -d : d;
        }
    }
    i64 total = -123;
    CHECK(fc_pair_distance(a, 100, -8, 8, &total) && total == expected);
    total = -123;
    CHECK(!fc_pair_distance(a, 101, -8, 8, &total) && total == -123);
    CHECK(!fc_pair_distance(a, 100, -7, 8, &total) && total == -123);
    CHECK(!fc_pair_distance(a, 100, 8, -8, &total) && total == -123);
    CHECK(!fc_pair_distance(a, 100, INT64_MIN, INT64_MAX, &total) && total == -123);
    CHECK(!fc_pair_distance(a, 2, -8, 8, &total) && total == -123);
    CHECK(fc_pair_distance(a, 0, -8, 8, &total) && total == -123);
    CHECK(fc_pair_distance(a, 1, -8, 8, &total) && total == -123);
    total = INT64_MAX;
    CHECK(!fc_pair_distance(a, 100, -8, 8, &total) && total == INT64_MAX);
    fc_arr_release(a);

    FcArr *b = fc_arr_new(&fc_t_u16, 100);
    expected = 0;
    for (i64 i = 0; i < 100; i++) {
        uint16_t x = (uint16_t)(1000 + i % 17);
        FC_ARR_PUSH(&b, uint16_t, x);
        for (i64 j = 0; j < i; j++) {
            i64 d = (i64)x - (1000 + j % 17);
            expected += d < 0 ? -d : d;
        }
    }
    total = 0;
    CHECK(fc_pair_distance(b, 100, 1000, 1016, &total) && total == expected);
    fc_arr_release(b);

    FcArr *unsupported = fc_arr_new(&fc_t_bool, 100);
    for (int i = 0; i < 100; i++) FC_ARR_PUSH(&unsupported, bool, false);
    total = 0;
    CHECK(!fc_pair_distance(unsupported, 100, 0, 1, &total) && total == 0);
    fc_arr_release(unsupported);
}

/* Check periodic arithmetic independently of generated code, including
 * guards that must leave the original accumulator untouched. */
static void test_periodic_dot(void) {
    const i64 ns[] = {-3, 0, 1, 14, 15, 16, 99, 100, 101, 1000};
    const i64 ps[] = {1, 2, 3, 6, 9, 17};
    for (usize a = 0; a < sizeof(ns)/sizeof(ns[0]); a++) {
        for (usize b = 0; b < sizeof(ps)/sizeof(ps[0]); b++) {
            for (usize c = 0; c < sizeof(ps)/sizeof(ps[0]); c++) {
                i64 n = ns[a], p = ps[b], q = ps[c], want = -123;
                for (i64 i = 0; i < n; i++) want += (i % p) * (i % q);
                i64 total = -123;
                CHECK(fc_periodic_dot(n, p, q, &total) && total == want);
            }
        }
    }
    i64 total = INT64_MAX;
    CHECK(!fc_periodic_dot(100, 3, 5, &total) && total == INT64_MAX);
    CHECK(fc_periodic_dot(INT64_MAX, 1, 2, &total) && total == INT64_MAX);
    total = -123;
    CHECK(!fc_periodic_dot(INT64_MAX, 3, 5, &total) && total == -123);
    CHECK(!fc_periodic_dot(100, 257, 263, &total) && total == -123);
    CHECK(!fc_periodic_dot(100, 0, 5, &total) && total == -123);
    CHECK(!fc_periodic_dot(100, 3, -5, &total) && total == -123);
    CHECK(!fc_periodic_dot(100, 65537, 1, &total) && total == -123);
    total = INT64_MIN;
    CHECK(fc_periodic_dot(2, 2, 2, &total) && total == INT64_MIN + 1);
    total = INT64_MAX - 1;
    CHECK(fc_periodic_dot(1, 2, 2, &total) && total == INT64_MAX - 1);
    CHECK(fc_periodic_dot(2, 2, 2, &total) && total == INT64_MAX);
    CHECK(!fc_periodic_dot(2, 2, 2, &total) && total == INT64_MAX);
    /* A loose per-term bound would reject this large, safe reduction. */
    total = 0;
    CHECK(fc_periodic_dot(INT64_MAX, 2, 2, &total) && total == INT64_MAX / 2);
    total = -123;
    CHECK(!fc_periodic_dot(INT64_MAX, 65536, 65536, &total) && total == -123);
}
