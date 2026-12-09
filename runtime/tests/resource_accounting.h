/* Test-only, single-threaded accounting of requested bytes.
 * No metadata allocations, no change to parent resize strategy.
 * Not RSS, allocator overhead, or transient physical peak. */
typedef struct {
    FcAlloc parent;
    usize allocations, resizes, frees, rejected;
    usize live, peak, resize_old_bytes;
    bool overflow;
} ResourceAccounting;

static void account_add(ResourceAccounting *s, usize *counter, usize n) {
    usize result;
    if (__builtin_add_overflow(*counter, n, &result)) {
        s->overflow = true;
        *counter = SIZE_MAX;
    } else {
        *counter = result;
    }
}

static void *account_request(void *ctx, void *old, usize old_size, usize new_size) {
    ResourceAccounting *s = ctx;
    bool had_old = old != NULL;
    if (!had_old) old_size = 0;
    void *p = s->parent.fn(s->parent.ctx, old, old_size, new_size);
    if (new_size && !p) {
        account_add(s, &s->rejected, 1);
        return NULL;
    }
    if (!new_size && !had_old) return p;
    if (!new_size) account_add(s, &s->frees, 1);
    else if (had_old) {
        account_add(s, &s->resizes, 1);
        account_add(s, &s->resize_old_bytes, old_size);
    }
    else account_add(s, &s->allocations, 1);
    if (!s->overflow) {
        if (old_size > s->live) s->overflow = true;
        else {
            s->live -= old_size;
            account_add(s, &s->live, new_size);
            if (s->live > s->peak) s->peak = s->live;
        }
    }
    return p;
}

static void test_resource_accounting(void) {
    FaultAlloc f = { .fail_at = 3 };
    ResourceAccounting s = { .parent = { fault_alloc, &f } };
    FcAlloc a = { account_request, &s };
    unsigned char *p = fc_alloc(a, 8);
    p[0] = 42;
    p = fc_realloc(a, p, 8, 16);
    CHECK(p[0] == 42 && p[15] == 0);
    CHECK(s.allocations == 1 && s.resizes == 1 && s.live == 16 && s.peak == 16);
    CHECK(a.fn(a.ctx, p, 16, 32) == NULL);
    CHECK(s.rejected == 1 && s.live == 16 && s.peak == 16 && p[0] == 42);
    fc_free(a, p, 16);
    CHECK(s.frees == 1 && s.live == 0 && s.peak == 16 && !s.overflow);
}

/* Bound logical resize work, not actual allocator copies or kernel latency. */
static void test_array_growth_accounting(void) {
    const usize sizes[] = { 4096, 16384 };
    for (usize k = 0; k < 2; k++) {
        usize n = sizes[k];
        FcAlloc saved = fc_rt_al;
        ResourceAccounting s = { .parent = saved };
        fc_rt_al = (FcAlloc){ account_request, &s };
        FcArr *a = fc_arr_new(&fc_t_int, 0);
        for (usize i = 0; i < n; i++) {
            i64 v = (i64)i;
            fc_arr_push(&a, &v);
        }
        CHECK(a->len == n && a->cap == n);
        CHECK(s.allocations == 2 && s.resizes == (k ? 12 : 10));
        CHECK(s.resize_old_bytes == (n - 4) * sizeof(i64));
        CHECK(s.peak == sizeof(FcArr) + n * sizeof(i64));
        CHECK(((i64 *)a->data)[0] == 0 && ((i64 *)a->data)[n-1] == (i64)n-1);
        fc_arr_release(a);
        fc_rt_al = saved;
        CHECK(s.live == 0 && s.frees == 2 && !s.overflow);
    }
}
