#include <stdio.h>
#include "server.h"

#define SWAP(a, b) do { int tmp = (a); \
        (a) = (b); (b) = tmp; } while (0)

int setup(int *events, int max_events, int timeout) {
#if defined(HAVE_EPOLL) && !defined(FORCE_SELECT) && HAVE_EPOLL_VERSION > 3
    return use_epoll(events, max_events, timeout * 2);
#else
    CHECK(max_events > 0 && timeout>=0, "the select loop needs events");
    return use_select(events, max_events, timeout * 2);
#endif
}
