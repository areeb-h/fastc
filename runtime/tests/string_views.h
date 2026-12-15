/* Included by test_main.c: string headers and kinds, and views into
 * strings and arrays. */

/* ADR 0080, L1: a 24-byte header for every string, the larger FcStrX only
 * for views, literals and strings with room. The tracker checks the size
 * of every free and resize, so a string taken for the wrong kind fails. */
_Static_assert(sizeof(FcStr) == 24, "a string header is 24 bytes");
_Static_assert(sizeof(FcStrX) == 40, "an extended string header is 40 bytes");
_Static_assert(offsetof(FcStrX, s) == 0, "an FcStrX starts with its FcStr");
static void test_string_kinds(void) {
    FcAlloc saved = fc_rt_al;
    FcTracker local = { .parent = fc_heap };
    fc_rt_al = fc_tracker_alloc(&local);

    /* A new string is plain: exactly its bytes, after the small header. */
    FcStr *s = fc_str_new("hello", 5);
    CHECK(fc_str_plain(s) && fc_str_cap(s) == 5 && !fc_str_owner(s));
    CHECK(s->ptr == (const char *)(s + 1) && s->ptr[5] == '\0');
    CHECK(local.live_bytes == sizeof(FcStr) + 5 + 1);

    /* Its first push gives it room: an FcStrX, its bytes moved intact. */
    FcStrX lit = FC_STR_FIXED(6, ", you!", NULL);
    fc_str_push(&s, &lit.s);
    CHECK(!fc_str_plain(s) && !fc_str_owner(s) && fc_str_cap(s) >= 11);
    CHECK(s->ptr == (const char *)((FcStrX *)s + 1) && s->len == 11);
    CHECK(memcmp(s->ptr, "hello, you!", 12) == 0);
    CHECK(local.live_bytes == sizeof(FcStrX) + fc_str_cap(s) + 1);
    const FcStr *grown = s;
    fc_str_push(&s, &FC_STR_FIXED(1, "?", NULL).s); /* room left: in place */
    CHECK(s == grown && s->len == 12 && memcmp(s->ptr, "hello, you!?", 13) == 0);
    fc_str_release(s); /* freed as 40 + cap + 1 */

    /* Each of an empty string and a long one, pushed onto. */
    FcStr *e = fc_str_new("", 0);
    CHECK(fc_str_plain(e) && local.live_bytes == sizeof(FcStr) + 1);
    fc_str_push(&e, &lit.s);
    CHECK(!fc_str_plain(e) && e->len == 6 && memcmp(e->ptr, ", you!", 7) == 0);
    fc_str_release(e);
    char big[300];
    memset(big, 'z', sizeof big);
    FcStr *b = fc_str_new(big, sizeof big);
    fc_str_push(&b, &lit.s);
    CHECK(b->len == 306 && b->ptr[0] == 'z' && b->ptr[299] == 'z' && memcmp(b->ptr + 300, ", you!", 7) == 0);

    /* A view of 64 bytes or more: an FcStrX of its own, no room, its root
     * kept alive. */
    FcStr *v = fc_str_slice(b, 10, 100, FC_LOC);
    CHECK(!fc_str_plain(v) && fc_str_owner(v) == b && fc_str_cap(v) == 0 && b->h.rc == 2);
    fc_str_release(b);
    CHECK(v->ptr[0] == 'z' && v->len == 90); /* the root lives on through v */
    fc_str_release(v); /* frees the view's 40 bytes, then the root */

    /* A finished buffer becomes a plain string, shrunk to its length. */
    FcBuf buf = { 0 };
    for (int i = 0; i < 100; i++) fc_buf_add(&buf, "0123456789", 10);
    FcStr *f = fc_buf_finish(&buf);
    CHECK(fc_str_plain(f) && f->len == 1000 && f->ptr[1000] == '\0');
    CHECK(local.live_bytes == sizeof(FcStr) + 1000 + 1);
    fc_str_release(f);

    /* A literal is never plain, so it is copied before it grows. */
    FcStr *l = &lit.s;
    CHECK(!fc_str_plain(l) && fc_str_cap(l) == 0 && !fc_str_owner(l));
    fc_str_push(&l, &lit.s);
    CHECK(l != &lit.s && l->len == 12 && lit.s.len == 6);
    fc_str_release(l);

    CHECK(local.live_count == 0 && local.live_bytes == 0);
    fc_rt_al = saved;
}

static void test_string_slice_views(void) {
    FcAlloc saved = fc_rt_al;
    FcTracker local = { .parent = fc_heap };
    fc_rt_al = fc_tracker_alloc(&local);
    FcStr *source = fc_str_new("x\xc3\xa9y", 4);
    usize allocations = local.total_allocs;
    FcStrX view = fc_str_slice_view(source, 1, 3, FC_LOC);
    CHECK(view.s.h.rc == -1 && view.cap == 0 && view.owner == source);
    CHECK(view.s.ptr == source->ptr + 1 && view.s.len == 2);
    CHECK(memcmp(view.s.ptr, "\xc3\xa9", 2) == 0);
    CHECK(local.total_allocs == allocations && local.live_count == 1);
    FcStrX empty = fc_str_slice_view(source, 4, 4, FC_LOC);
    CHECK(empty.s.len == 0 && empty.s.ptr == source->ptr + 4);
    CHECK(fc_str_eq(&empty.s, &FC_STR_FIXED(0, "", NULL).s));
    FcStr *whole = fc_str_slice(&view.s, 0, 2, FC_LOC); /* not the stack header */
    CHECK(whole != &view.s && whole->len == 2 && !fc_str_owner(whole));
    fc_str_release(whole);
    EXPECT_PANIC((void)fc_str_slice_view(source, -1, 3, FC_LOC));
    EXPECT_PANIC((void)fc_str_slice_view(source, 0, 5, FC_LOC));
    EXPECT_PANIC((void)fc_str_slice_view(source, 3, 1, FC_LOC));
    EXPECT_PANIC((void)fc_str_slice_view(source, 2, 3, FC_LOC));
    EXPECT_PANIC((void)fc_str_slice_view(source, 1, 2, FC_LOC));
    fc_str_release(source);
    CHECK(local.live_count == 0);
    fc_rt_al = saved;
}

/* ADR 0049: views share their root's elements, copy before a change, and
 * free everything once the last one goes. */
static void test_array_slices(void) {
    FcAlloc saved = fc_rt_al;
    ResourceAccounting s = { .parent = saved };
    fc_rt_al = (FcAlloc){ account_request, &s };
    FcArr *a = fc_arr_new(&fc_t_int, 0);
    for (i64 i = 0; i < 100; i++) fc_arr_push(&a, &i);
    usize before = s.allocations;
    FcArr *v = fc_arr_slice(a, 10, 90, FC_LOC); /* 640 bytes: a view */
    CHECK(fc_arr_owner(v) == a && v->len == 80 && v->cap == 80 && ((i64 *)v->data)[0] == 10);
    CHECK(s.allocations == before + 1);
    FcArr *w = fc_arr_slice(v, 5, 15, FC_LOC); /* points at the root */
    CHECK(fc_arr_owner(w) == a && ((i64 *)w->data)[0] == 15);
    FcArr *c = fc_arr_slice(a, 0, 3, FC_LOC); /* 24 bytes: a copy */
    CHECK(!fc_arr_owner(c) && c->len == 3 && ((i64 *)c->data)[2] == 2);
    FcArr *all = fc_arr_slice(a, 0, 100, FC_LOC);
    CHECK(all == a && a->h.rc == 4);
    fc_arr_release(all);
    i64 x = 7;
    fc_arr_push(&v, &x); /* copies before changing */
    CHECK(!fc_arr_owner(v) && v->len == 81 && ((i64 *)v->data)[80] == 7);
    CHECK(((i64 *)a->data)[10] == 10 && a->h.rc == 2);
    fc_arr_append(&c, w);
    CHECK(c->len == 13 && ((i64 *)c->data)[3] == 15);
    fc_arr_append(&c, c);
    CHECK(c->len == 26 && ((i64 *)c->data)[13] == 0 && ((i64 *)c->data)[25] == 24);
    fc_arr_release(a); /* w still holds the root */
    CHECK(((i64 *)w->data)[9] == 24);
    fc_arr_release(w);
    fc_arr_release(v);
    fc_arr_release(c);
    fc_rt_al = saved;
    CHECK(s.live == 0 && !s.overflow);
}

static void test_string_views(void) {
    FcAlloc saved = fc_rt_al;
    ResourceAccounting s = { .parent = saved };
    fc_rt_al = (FcAlloc){ account_request, &s };
    char text[201];
    for (int i = 0; i < 200; i++) text[i] = (char)('a' + i % 26);
    text[100] = ',';
    text[200] = '\0';
    FcStr *a = fc_str_new(text, 200);
    usize before = s.allocations;
    FcStr *v = fc_str_slice(a, 10, 90, FC_LOC); /* 80 bytes: a view */
    CHECK(fc_str_owner(v) == a && v->len == 80 && fc_str_cap(v) == 0 && v->ptr == a->ptr + 10);
    CHECK(s.allocations == before + 1);
    FcStr *w = fc_str_slice(v, 5, 75, FC_LOC); /* points at the root */
    CHECK(fc_str_owner(w) == a && w->ptr == a->ptr + 15);
    FcStr *c = fc_str_slice(a, 0, 3, FC_LOC); /* 3 bytes: a copy */
    CHECK(!fc_str_owner(c) && c->len == 3 && c->ptr[3] == '\0');
    FcStr *all = fc_str_slice(a, 0, 200, FC_LOC);
    CHECK(all == a && a->h.rc == 4);
    fc_str_release(all);
    FcStr *tail = fc_str_slice_from(a, 120, FC_LOC); /* ends at the root's NUL */
    CHECK(fc_str_owner(tail) == a && fc_cstr_borrow(tail, FC_LOC) == tail->ptr);
    const char *borrowed = fc_cstr_borrow(v, FC_LOC); /* stops early: a copy */
    CHECK(borrowed != v->ptr && strlen(borrowed) == 80);
    fc_cstr_done(v, borrowed);
    FcStr *x = fc_str_new("!", 1);
    fc_str_push(&v, x); /* copies before changing */
    CHECK(!fc_str_owner(v) && v->len == 81 && v->ptr[80] == '!' && v->ptr[81] == '\0');
    CHECK(a->ptr[90] == text[90] && a->h.rc == 3);
    FcStr *sep = fc_str_new(",", 1), *left = NULL, *right = NULL;
    CHECK(fc_str_split_once(a, sep, &left, &right, FC_LOC));
    CHECK(fc_str_owner(left) == a && left->len == 100 && fc_str_owner(right) == a && right->len == 99);
    usize at = 0;
    FcStr *piece = NULL;
    CHECK(fc_str_next_split(a, sep, &at, &piece, FC_LOC) && fc_str_owner(piece) == a);
    CHECK(fc_str_next_split(a, sep, &at, &piece, FC_LOC) && piece->len == 99);
    CHECK(!fc_str_next_split(a, sep, &at, &piece, FC_LOC) && !piece);
    FcStr *num = fc_str_new("1.5e5", 5);
    FcStr *n3 = fc_str_slice(num, 0, 3, FC_LOC);
    f64 f = 0;
    CHECK(fc_str_to_float(n3, &f) && f == 1.5);
    fc_str_release(a); /* the views still hold the root */
    CHECK(w->ptr[69] == text[84] && tail->ptr[79] == text[199]);
    FcStr *list[] = { v, w, c, tail, x, sep, left, right, num, n3 };
    for (usize i = 0; i < sizeof list / sizeof *list; i++) fc_str_release(list[i]);
    fc_rt_al = saved;
    CHECK(s.live == 0 && !s.overflow);
}
