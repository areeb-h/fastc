#ifndef FASTC_RESEARCH_ABI_H
#define FASTC_RESEARCH_ABI_H
#include <stdint.h>
#include <stddef.h>
/* Trusted caller: readable input and writable, aligned output, disjoint.
 * No runtime objects cross this boundary. Single-threaded prototype. */
#define FC_ABI_VERSION 1u
#define FC_ABI_OK 0
#define FC_ABI_INVALID 1
#define FC_ABI_LIMIT 2
uint32_t fc_abi_version(void);
int32_t fc_abi_keyword(const uint8_t *input, size_t length, int64_t *result);
int32_t fc_abi_keyword_view(const uint8_t *input, size_t length, int64_t *result);
void fc_abi_init(void);
int fc_abi_finish(void);
#endif
