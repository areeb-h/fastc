/* The JSON decoder's scratch stack (src/scratch.c). Included by rt.h,
 * whose types it uses. */
#ifndef FC_SCRATCH_H
#define FC_SCRATCH_H

/* Internal scheduler context: the scratch buffers have one owner. A
 * zero-initialized state is empty; exchange moves ownership in both
 * directions without changing the decoder's hot path. Never copy a live
 * state, and dispose only a detached, empty stack. */
typedef struct FcScratchFrame FcScratchFrame;
typedef struct {
    char *base;
    usize used, cap;
    FcScratchFrame *frames;
    usize depth, room;
} FcScratchState;
void fc_scratch_exchange(FcScratchState *state);
void fc_scratch_dispose(FcScratchState *state);

/* The JSON decoder's scratch stack (ADR 0080, L3). */
usize  fc_scratch_mark(void);                                  /* opens an array */
void   fc_scratch_push(const FcType *et, const void *elem);     /* moves the element in */
FcArr *fc_scratch_take(const FcType *et, usize mark);          /* closes it: exact size */
usize  fc_scratch_depth(void);                                 /* the arrays open */
void   fc_scratch_unwind(usize depth);                         /* closes and releases those above depth */

/* A task's own scratch stack (ADR 0107). User code runs while an array is
 * being decoded (a `json(check: …)` function), so a task may wait with
 * arrays open, and another may decode meanwhile. While the task runs, `own`
 * holds the arrays open around it; while it waits, its own. A stack with
 * none open stays where it is, so a task that waits outside a decoder keeps
 * no buffer, and `own` is then empty. */
static inline void fc_scratch_enter(FcScratchState *own) {
    if (own->depth || fc_scratch_depth()) fc_scratch_exchange(own);
}
static inline void fc_scratch_leave(FcScratchState *own) {
    if (own->depth || fc_scratch_depth()) fc_scratch_exchange(own);
    if (!own->depth) fc_scratch_dispose(own);
}

#endif
