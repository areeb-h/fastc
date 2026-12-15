/* Included by test_main.c: what a small map costs (ADR 0098). The
 * tracker records every block exactly, so these checks pin the header's
 * size, the first entry block's room and when the index appears. */
static void test_map_layout(void) {
    FcAlloc saved = fc_rt_al;
    FcTracker local = { .parent = fc_heap };
    fc_rt_al = fc_tracker_alloc(&local);
    const usize e = 24; /* {int: int}: hash, key, value */

    FcMap *m = fc_map_new(&fc_t_int, &fc_t_int);
    CHECK(sizeof(void *) != 8 || sizeof(FcMap) == 64);
    CHECK(local.live_bytes == sizeof(FcMap) && local.live_count == 1);
    for (i64 k = 1; k <= 17; k++) {
        i64 v = k * 10;
        fc_map_set(&m, &k, &v, FC_LOC);
        /* Room for 2, then 4, 8, 16, 32; an index of 4-byte slots
         * (at least 16, twice the room) from the 9th entry. */
        usize room = k <= 2 ? 2 : k <= 4 ? 4 : k <= 8 ? 8 : k <= 16 ? 16 : 32;
        usize slots = k <= 8 ? 0 : room * 2 < 16 ? 16 : room * 2;
        CHECK(m->cap == room && m->len == (uint32_t)k);
        CHECK(local.live_bytes == sizeof(FcMap) + room * e + slots * 4);
        CHECK(local.live_count == (slots ? 3u : 2u));
        for (i64 q = 1; q <= 18; q++) {
            const i64 *f = fc_map_find(m, &q);
            CHECK(q <= k ? f && *f == q * 10 : f == NULL);
        }
    }

    /* The shared empty map, `{}`: immortal, read like any empty map,
     * and copied into a map of its own by the first change. */
    static FcMap empty = FC_MAP_EMPTY(&fc_t_str, &fc_t_int);
    FcMap *em = fc_map_retain(&empty);
    fc_map_release(em);
    fc_map_release(&empty);
    FcStrX ka = FC_STR_FIXED(1, "a", NULL);
    FcStr *kp = &ka.s;
    i64 nine = 9;
    usize before = local.live_count, at = 0;
    CHECK(empty.h.rc == -1 && !fc_map_find(em, &kp) && !fc_map_contains(em, &kp) && em->len == 0);
    CHECK(!fc_map_next(em, &at) && !fc_map_remove(&em, &kp, &nine) && em == &empty);
    FcArr *ks = fc_map_keys(em);
    CHECK(ks->len == 0);
    fc_arr_release(ks);
    FcMap *fresh = fc_map_new(&fc_t_str, &fc_t_int);
    CHECK(fc_map_eq(em, fresh) && fc_map_eq(fresh, em));
    fc_map_release(fresh);
    CHECK(local.live_count == before);
    fc_map_set(&em, &kp, &nine, FC_LOC);
    CHECK(em != &empty && em->h.rc == 1 && em->len == 1 && *(const i64 *)fc_map_find(em, &kp) == 9);
    CHECK(empty.h.rc == -1 && empty.len == 0 && empty.entries == NULL);
    fc_map_release(em);
    CHECK(local.live_count == before);

    /* Removing back down to a scanned map keeps every remaining entry
     * findable and in order. */
    for (i64 k = 1; k <= 14; k++) {
        i64 out = 0;
        CHECK(fc_map_remove(&m, &k, &out) && out == k * 10);
    }
    usize i = 0;
    i64 want = 15;
    for (const char *ent; (ent = fc_map_next(m, &i)); want++)
        CHECK(*(const i64 *)(ent + 8) == want && *(const i64 *)(ent + m->voff) == want * 10);
    CHECK(want == 18 && m->len == 3);

    /* A copy of a 1-entry map gets room for 2, and a shared map is copied
     * before it changes. */
    FcMap *one = fc_map_new(&fc_t_int, &fc_t_int);
    i64 k1 = 7, v1 = 70, k2 = 8, v2 = 80;
    fc_map_set(&one, &k1, &v1, FC_LOC);
    FcMap *c = fc_map_copy(one);
    CHECK(c->cap == 2 && c->len == 1 && *(const i64 *)fc_map_find(c, &k1) == 70);
    FcMap *shared = fc_map_retain(one);
    fc_map_set(&one, &k2, &v2, FC_LOC);
    CHECK(one != shared && one->cap == 2 && one->len == 2 && shared->len == 1);
    CHECK(fc_map_find(shared, &k2) == NULL && *(const i64 *)fc_map_find(one, &k2) == 80);

    /* Sizes that aren't multiples of 8: a 1-byte key, a 4-byte value.
     * get and remove write exactly the value's 4 bytes. */
    FcMap *odd = fc_map_new(&fc_t_bool, &fc_t_i32);
    CHECK(odd->voff == 16 && odd->esize == 24);
    bool yes = true, no = false;
    int32_t ten = 10, twenty = 20;
    fc_map_set(&odd, &yes, &ten, FC_LOC);
    fc_map_set(&odd, &no, &twenty, FC_LOC);
    unsigned char got[8];
    memset(got, 0xAB, sizeof got);
    CHECK(fc_map_get(odd, &no, got));
    int32_t g;
    memcpy(&g, got, 4);
    CHECK(g == 20 && got[4] == 0xAB && got[7] == 0xAB);
    memset(got, 0xCD, sizeof got);
    CHECK(fc_map_remove(&odd, &yes, got));
    memcpy(&g, got, 4);
    CHECK(g == 10 && got[4] == 0xCD && odd->len == 1);
    fc_map_release(odd);

    fc_map_release(m);
    fc_map_release(one);
    fc_map_release(shared);
    fc_map_release(c);
    CHECK(local.live_bytes == 0 && local.live_count == 0);
    fc_rt_al = saved;
}
