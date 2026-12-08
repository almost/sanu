// A copy of tree-sitter-language 0.1.7's wasm/include/assert.h (MIT, the
// tree-sitter authors) with one change: __assert_fail is static, so that each
// grammar's copy stays inside its own object and the link does not fail with
// "duplicate symbol: __assert_fail". It also defines static_assert, which C++'s
// scanner uses. bin/wasm puts this directory first.
#ifndef TREE_SITTER_WASM_ASSERT_H_
#define TREE_SITTER_WASM_ASSERT_H_

#ifdef NDEBUG
#define assert(e) ((void)0)
#else
static __attribute__((noreturn, unused)) void __assert_fail(const char *assertion, const char *file, unsigned line, const char *function) {
    __builtin_trap();
}
#define assert(expression) \
  ((expression) ? (void)0 : __assert_fail(#expression, __FILE__, __LINE__, __func__))
#endif

#ifndef static_assert
#define static_assert _Static_assert
#endif

#endif // TREE_SITTER_WASM_ASSERT_H_
