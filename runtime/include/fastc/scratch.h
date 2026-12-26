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

/* A record, sum, optional or tuple handed over (ADR 0067, O7): its bytes,
 * and zeros in its place, which its release accepts. */
#define FC_VALUE_MOVED(p) ({ __typeof__(*(p)) fc_moved_v = *(p); memset((p), 0, sizeof *(p)); fc_moved_v; })

#endif
