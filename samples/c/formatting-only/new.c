#include <string.h>

static int compare(const char *a, const char *b) {
    if (a == NULL || b == NULL)
        return a == b ? 0 : 1;
    return strcmp(a, b);
}
