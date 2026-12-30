#include "fastc/rt.h"

/* ADR 0080, L3: the JSON decoder's scratch stack. An array being decoded
 * keeps its elements here, from its frame's start up; an array nested in
 * it opens a frame above them and is taken before its parent pushes
 * again, so each array's elements stay contiguous. At `]` they move into
 * an array allocated once, at its final size.
 *
 * An array whose elements pass FC_SCRATCH_SPILL bytes spills: they move
 * to an ordinary array with room for twice as many, and its later
 * elements are pushed there, doubling as before L3. Copying a large
 * array out of the stack would hold both at once, and the stack would
 * grow to the largest array decoded; spilling keeps it to about
 * FC_SCRATCH_SPILL bytes for each open array.
 *
 * The stack is per thread and comes from the heap itself, not the
 * program's allocator: it outlives regions and the tracker's scopes.
 * Spilled arrays come from the program's allocator, as any array does.
 * When the stack empties it keeps up to FC_SCRATCH_KEEP bytes. */
#define FC_SCRATCH_SPILL ((usize)64 << 10)
#define FC_SCRATCH_KEEP ((usize)1 << 20)
/* The first push fixes the element descriptor, including how to drop
 * values during cancellation. Empty frames have no descriptor. */
struct FcScratchFrame {
    usize start; /* its elements', aligned */
    usize below; /* where the array under it ends, which closing it puts back */
    FcArr *spill;
    const FcType *et;
};
typedef FcScratchFrame ScratchFrame;
static _Thread_local FcScratchState scratch;

/* Transfer the descriptors, not the arrays. The decoder still accesses
 * its original thread-local storage directly. */
void fc_scratch_exchange(FcScratchState *state) {
    FcScratchState old = scratch;
    scratch = *state;
    *state = old;
}

void fc_scratch_dispose(FcScratchState *state) {
    if (state->depth) fc_panic(FC_LOC, "disposing a live decoder scratch stack");
    if (state->base) fc_free(fc_heap, state->base, state->cap);
    if (state->frames) fc_free(fc_heap, state->frames, state->room * sizeof(ScratchFrame));
    *state = (FcScratchState){0};
}

static void *scratch_grow(void *p, usize *cap, usize need, usize first, usize size) {
    if (need <= *cap) return p;
    usize c = *cap ? *cap : first;
    while (c < need) c = fc_mul_size(c, 2);
    p = fc_grow(fc_heap, p, fc_mul_size(*cap, size), fc_mul_size(c, size));
    *cap = c;
    return p;
}

usize fc_scratch_mark(void) {
    usize below = scratch.used, at = (below + 7) & ~(usize)7;
    if (at < below) fc_panic(FC_LOC, "array size overflow");
    scratch.used = at; /* within cap: cap is a multiple of 4096, used <= cap */
    scratch.frames = scratch_grow(scratch.frames, &scratch.room, scratch.depth + 1, 16, sizeof(ScratchFrame));
    scratch.frames[scratch.depth] = (ScratchFrame){ at, below, NULL, NULL };
    return scratch.depth++;
}

/* Moves one element of type `et` into the innermost open array: onto the
 * stack, or into its spilled array. A zero-sized element takes one byte,
 * so the count is still the bytes used divided by the step. */
void fc_scratch_push(const FcType *et, const void *elem) {
    if (!scratch.depth) fc_panic(FC_LOC, "the decoder's scratch stack is inconsistent (runtime bug)");
    ScratchFrame *f = &scratch.frames[scratch.depth - 1];
    if (!et || (f->et && f->et != et)) fc_panic(FC_LOC, "inconsistent decoder element type (runtime bug)");
    f->et = et;
    if (f->spill) {
        fc_arr_push(&f->spill, elem);
        return;
    }
    usize size = fc_type_size(et), step = size ? size : 1;
    if (step > FC_SCRATCH_SPILL - (scratch.used - f->start)) {
        usize n = (scratch.used - f->start) / step;
        FcArr *a = fc_arr_new(et, fc_mul_size(n + 1, 2));
        if (n && size) memcpy(a->data, scratch.base + f->start, n * size);
        a->len = n;
        scratch.used = f->start;
        f->spill = a;
        fc_arr_push(&f->spill, elem);
        return;
    }
    if (step > SIZE_MAX - scratch.used) fc_panic(FC_LOC, "array size overflow");
    scratch.base = scratch_grow(scratch.base, &scratch.cap, scratch.used + step, 4096, 1);
    if (size) memcpy(scratch.base + scratch.used, elem, size);
    scratch.used += step;
}

usize fc_scratch_depth(void) {
    return scratch.depth;
}

static void scratch_rewind(usize below) {
    scratch.depth--;
    scratch.used = below;
    if (!scratch.depth && scratch.cap > FC_SCRATCH_KEEP) {
        fc_free(fc_heap, scratch.base, scratch.cap);
        scratch.base = NULL;
        scratch.cap = scratch.used = 0;
    }
}

/* Move into a result of exactly the element count, or return the spill. */
FcArr *fc_scratch_take(const FcType *et, usize mark) {
    if (!scratch.depth || mark != scratch.depth - 1)
        fc_panic(FC_LOC, "the decoder's scratch stack is inconsistent (runtime bug)");
    ScratchFrame f = scratch.frames[mark];
    if (!et || (f.et && f.et != et)) fc_panic(FC_LOC, "inconsistent decoder element type (runtime bug)");
    usize es = fc_type_size(et), step = es ? es : 1;
    FcArr *a = f.spill;
    if (!a) {
        if ((scratch.used - f.start) % step) fc_panic(FC_LOC, "the decoder's scratch stack is inconsistent (runtime bug)");
        usize n = (scratch.used - f.start) / step;
        a = fc_arr_new(et, n);
        if (n && es) memcpy(a->data, scratch.base + f.start, n * es);
        a->len = n;
    }
    scratch_rewind(f.below);
    return a;
}

/* Cancellation (ADR 0107): drop pending elements in place, even when
 * there is no memory left for a temporary result array. */
void fc_scratch_unwind(usize depth) {
    if (depth > scratch.depth) fc_panic(FC_LOC, "invalid decoder unwind depth (runtime bug)");
    while (scratch.depth > depth) {
        ScratchFrame f = scratch.frames[scratch.depth - 1];
        if (f.spill) {
            fc_arr_release(f.spill);
        } else if (f.et && fc_type_drops(f.et)) {
            usize es = fc_type_size(f.et);
            if (!es || (scratch.used - f.start) % es)
                fc_panic(FC_LOC, "invalid decoder element size (runtime bug)");
            for (usize at = f.start; at < scratch.used; at += es)
                fc_val_release(f.et, scratch.base + at);
        }
        scratch_rewind(f.below);
    }
}
