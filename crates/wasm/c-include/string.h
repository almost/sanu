// Ours, on top of tree-sitter-language 0.1.7's wasm/include/string.h, which lacks
// memchr, strchr and strcmp. src/lib.rs defines them.
#ifndef SANU_WASM_STRING_H_
#define SANU_WASM_STRING_H_

#include_next <string.h>

void *memchr(const void *block, int value, size_t count);
char *strchr(const char *text, int value);
int strcmp(const char *left, const char *right);

#endif // SANU_WASM_STRING_H_
