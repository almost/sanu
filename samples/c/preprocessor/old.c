#include <stdio.h>
#include "server.h"

#define SWAP(a, b) do { int swap_tmp = (a); \
        (a) = (b); (b) = swap_tmp; } while (0)

int setup(int *events, int max_events, int timeout) {
#if defined(HAVE_EPOLL) && !defined(FORCE_SELECT) && HAVE_EPOLL_VERSION > 2
    return use_epoll(events, max_events, timeout);
#else
    CHECK(max_events > 0 && timeout >= 0, "the select loop needs events");
    return use_select(events, max_events, timeout);
#endif
}
