// Ours. tree-sitter-language 0.1.7's wasm headers have no wchar.h, and the scanners
// of PHP and C++ want wchar_t. On wasm32 it is a 32-bit int, as in wasi-libc.
#ifndef SANU_WASM_WCHAR_H_
#define SANU_WASM_WCHAR_H_

typedef int wchar_t;
typedef int wint_t;

#endif // SANU_WASM_WCHAR_H_
