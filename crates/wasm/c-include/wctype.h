// Ours, on top of tree-sitter-language 0.1.7's wasm/include/wctype.h, which has
// only ASCII isw functions defined `static inline`. Ruby's scanner also calls
// iswlower and iswupper, and others call iswxdigit. src/lib.rs defines these and
// towlower and towupper (with Unicode), so each header here only declares them.
#ifndef SANU_WASM_WCTYPE_H_
#define SANU_WASM_WCTYPE_H_

#include <wchar.h>
#include_next <wctype.h>

int iswlower(wint_t wch);
int iswupper(wint_t wch);
int iswxdigit(wint_t wch);
wint_t towlower(wint_t wch);
wint_t towupper(wint_t wch);

#endif // SANU_WASM_WCTYPE_H_
