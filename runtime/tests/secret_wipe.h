/* Spy allocator: verifies every freed block of interest was completely wiped
 * to zero BEFORE release (while still live, so ASan-clean). */
typedef struct {
    FcAlloc parent;
    usize frees_checked;
    usize dirty_frees;
    const void *watch_ptr;
    usize watch_len;
    bool watch_wiped;
} SecretSpy;

static bool is_all_zero(const void *p, usize n) {
    const unsigned char *b = p;
    for (usize i = 0; i < n; i++)
        if (b[i] != 0) return false;
    return true;
}

static void *secret_spy_fn(void *ctx, void *old, usize old_size, usize new_size) {
    SecretSpy *s = ctx;
    if (old && new_size == 0) {
        if (s->watch_ptr) {
            uintptr_t lo = (uintptr_t)old, wp = (uintptr_t)s->watch_ptr;
            if (wp >= lo && wp - lo + s->watch_len <= old_size) {
                s->watch_wiped = is_all_zero(s->watch_ptr, s->watch_len);
            } else if (old_size >= 300 * 1024) {
                s->frees_checked++;
                if (!is_all_zero(old, old_size)) s->dirty_frees++;
            }
        } else {
            s->frees_checked++;
            if (!is_all_zero(old, old_size)) s->dirty_frees++;
        }
    }
    return s->parent.fn(s->parent.ctx, old, old_size, new_size);
}

static void test_secret_zeroization(void) {
    CHECK(fc_secret_live() == 0);
    /* Direct fc_wipe on a stack buffer. */
    unsigned char stack_buf[64];
    memset(stack_buf, 0xA5, sizeof stack_buf);
    fc_wipe(stack_buf, sizeof stack_buf);
    CHECK(is_all_zero(stack_buf, sizeof stack_buf));

    /* Spy allocator: track -> grow -> shrink -> free must wipe every old block. */
    SecretSpy spy = { .parent = fc_heap };
    FcAlloc al = { secret_spy_fn, &spy };
    unsigned char *p = fc_alloc(al, 32);
    memset(p, 0x5A, 32);
    fc_secret_track(p);
    CHECK(fc_secret_live() == 1);
    p = fc_grow(al, p, 32, 128);
    CHECK(spy.frees_checked == 1 && spy.dirty_frees == 0);
    CHECK(p[0] == 0x5A && p[31] == 0x5A);
    memset(p + 32, 0x7E, 96);
    p = fc_realloc(al, p, 128, 16);
    CHECK(spy.frees_checked == 2 && spy.dirty_frees == 0);
    CHECK(p[0] == 0x5A && p[15] == 0x5A);
    fc_free(al, p, 16);
    CHECK(spy.frees_checked == 3 && spy.dirty_frees == 0);
    CHECK(fc_secret_live() == 0);

    /* Strings: push, COW clone, <64 slice, and bytes conversion wipe cleanly. */
    FcAlloc saved = fc_rt_al;
    FcStr *suffix = fc_str_new("-ext", 4);
    spy = (SecretSpy){ .parent = fc_heap };
    fc_rt_al = (FcAlloc){ secret_spy_fn, &spy };
    FcStr *s1 = fc_str_new("top-secret-token-1234", 21);
    fc_secret_mark(&s1, &fc_t_str);
    FcStr *s2 = fc_str_retain(s1);
    fc_str_push(&s2, suffix); /* COW clone + push */
    FcStr *sub = fc_str_slice(s1, 0, 10, FC_LOC); /* <64 byte copy */
    FcArr *bs = fc_str_bytes(s1);
    fc_str_release(s1);
    fc_str_release(s2);
    fc_str_release(sub);
    fc_arr_release(bs);
    CHECK(spy.dirty_frees == 0);
    fc_rt_al = saved;
    fc_str_release(suffix);
    CHECK(fc_secret_live() == 0);

    /* Arrays: inline -> external transition, resize, COW clone, pop, truncate. */
    spy = (SecretSpy){ .parent = fc_heap };
    fc_rt_al = (FcAlloc){ secret_spy_fn, &spy };
    FcArr *a = fc_arr_new(&fc_t_byte, 16);
    memset(a->data, 0x3C, 16);
    a->len = 16;
    fc_secret_track_arr(a);
    FcArr *a2 = fc_arr_retain(a);
    /* Push past inline max (1024) triggers COW + inline->ext resize + ext grow. */
    uint8_t *dst = fc_arr_push_bytes(&a2, 2000);
    memset(dst, 0xC3, 2000);
    uint8_t popped = 0;
    fc_arr_pop(&a2, &popped, FC_LOC);
    CHECK(popped == 0xC3);
    CHECK(((unsigned char *)a2->data)[a2->len] == 0);
    fc_arr_truncate(&a2, 8, FC_LOC);
    CHECK(is_all_zero((unsigned char *)a2->data + 8, 100));
    fc_arr_release(a);
    fc_arr_release(a2);
    CHECK(spy.frees_checked >= 3 && spy.dirty_frees == 0);
    fc_rt_al = saved;
    CHECK(fc_secret_live() == 0);

    /* Map holding secret values: remove, compact, resize, free. */
    typedef struct { i64 v_; } TestSecretInt;
    static const FcField ts_fields[] = { { "value", 0, &fc_t_int } };
    static const FcType ts_ty = {
        .kind = FC_T_REC, .nfields = 1, .fields = ts_fields,
        .name = "TestSecret", .size = sizeof(TestSecretInt), .drop = true, .secret = true,
    };
    spy = (SecretSpy){ .parent = fc_heap };
    fc_rt_al = (FcAlloc){ secret_spy_fn, &spy };
    FcMap *m = fc_map_new(&fc_t_int, &ts_ty);
    for (i64 i = 0; i < 32; i++) {
        TestSecretInt sv = { .v_ = 0x1111111111111111ll + i };
        fc_map_set(&m, &i, &sv, FC_LOC);
    }
    for (i64 i = 0; i < 20; i++) {
        TestSecretInt out = { 0 };
        CHECK(fc_map_remove(&m, &i, &out));
        CHECK(out.v_ == 0x1111111111111111ll + i);
        fc_wipe(&out, sizeof out);
    }
    fc_map_release(m);
    CHECK(spy.frees_checked >= 3 && spy.dirty_frees == 0);
    fc_rt_al = saved;
    CHECK(fc_secret_live() == 0);

    /* Region exit: both chunk-allocated and taken-block secrets are wiped. */
    spy = (SecretSpy){ .parent = fc_heap };
    FcRegion reg;
    FcAlloc ral = fc_region_alloc(&reg, (FcAlloc){ secret_spy_fn, &spy });
    unsigned char *small = fc_alloc(ral, 64);
    memset(small, 0xEE, 64);
    fc_secret_track(small);
    spy.watch_ptr = small;
    spy.watch_len = 64;
    unsigned char *large = fc_alloc(ral, 300 * 1024);
    memset(large, 0xDD, 300 * 1024);
    fc_secret_track(large);
    CHECK(fc_secret_live() == 2);
    fc_region_free(&reg);
    CHECK(fc_secret_live() == 0);
    CHECK(spy.watch_wiped && spy.frees_checked == 1 && spy.dirty_frees == 0);

    /* A small region among many secrets elsewhere: its own are untracked
     * and wiped, the others stay. One with more blocks than the table has
     * slots too. */
    void *held[200];
    for (usize i = 0; i < 200; i++) fc_secret_track(held[i] = fc_alloc(fc_heap, 24));
    for (usize blocks = 3; blocks <= 3000; blocks *= 1000) {
        spy = (SecretSpy){ .parent = fc_heap };
        ral = fc_region_alloc(&reg, (FcAlloc){ secret_spy_fn, &spy });
        for (usize i = 0; i < blocks; i++) {
            unsigned char *b = fc_alloc(ral, 40);
            memset(b, 0xEE, 40);
            if (i % 2 == 0) fc_secret_track(b);
            if (i == 2) spy.watch_ptr = b;
        }
        spy.watch_len = 40;
        CHECK(fc_secret_live() == 200 + (blocks + 1) / 2);
        fc_region_free(&reg);
        CHECK(fc_secret_live() == 200 && spy.watch_wiped);
        for (usize i = 0; i < 200; i++) CHECK(fc_secret_is_tracked(held[i]));
    }
    for (usize i = 0; i < 200; i++) fc_free(fc_heap, held[i], 24);
    CHECK(fc_secret_live() == 0);

    /* Text built from a secret string: every block it grew through is
     * wiped, its inline bytes too, and the result is secret. */
    FcStr *plain = fc_str_new("plain", 5), *key = fc_str_new("0123456789abcdef", 16);
    fc_secret_mark(&key, &fc_t_str);
    for (int times = 1; times <= 40; times += 39) {
        spy = (SecretSpy){ .parent = fc_heap };
        fc_rt_al = (FcAlloc){ secret_spy_fn, &spy };
        FcBuf text = { 0 };
        fc_buf_str(&text, plain);
        CHECK(!text.secret);
        for (int i = 0; i < times; i++) fc_buf_str(&text, key);
        CHECK(text.secret);
        FcStr *built = fc_buf_finish(&text);
        CHECK(is_all_zero(text.small, sizeof text.small));
        CHECK(built->len == 5 + 16 * (usize)times && fc_secret_str_is_tracked(built));
        fc_str_release(built);
        FcBuf dropped = { 0 };
        for (int i = 0; i < times; i++) fc_buf_str(&dropped, key);
        fc_buf_drop(&dropped);
        CHECK(is_all_zero(dropped.small, sizeof dropped.small));
        CHECK(spy.dirty_frees == 0);
        fc_rt_al = saved;
    }
    /* A string shown inside a container too. */
    spy = (SecretSpy){ .parent = fc_heap };
    fc_rt_al = (FcAlloc){ secret_spy_fn, &spy };
    FcType strs = { .kind = FC_T_ARR, .elem = &fc_t_str, .drop = true };
    FcArr *keys = fc_arr_new(&fc_t_str, 1);
    ((FcStr **)keys->data)[0] = fc_str_retain(key);
    keys->len = 1;
    FcBuf listed = { 0 };
    fc_fmt(&listed, &strs, &keys, NULL);
    CHECK(listed.secret);
    FcStr *list = fc_buf_finish(&listed);
    CHECK(list->len == 20 && fc_secret_str_is_tracked(list));
    fc_str_release(list);
    CHECK(spy.dirty_frees == 0);
    fc_arr_release(keys);
    fc_rt_al = saved;
    fc_str_release(plain);
    fc_str_release(key);
    CHECK(fc_secret_live() == 0);

    /* Overflow past the 256-slot inline secret table and shrink back cleanly. */
    enum { MANY = 300 };
    void *ptrs[MANY];
    spy = (SecretSpy){ .parent = fc_heap };
    al = (FcAlloc){ secret_spy_fn, &spy };
    for (int i = 0; i < MANY; i++) {
        ptrs[i] = fc_alloc(al, 24);
        memset(ptrs[i], (unsigned char)(i + 1), 24);
        fc_secret_track(ptrs[i]);
    }
    CHECK(fc_secret_live() == MANY);
    for (int i = 0; i < MANY; i++) fc_free(al, ptrs[i], 24);
    CHECK(fc_secret_live() == 0);
    CHECK(spy.frees_checked == MANY && spy.dirty_frees == 0);
}
