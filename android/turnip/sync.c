/* Même chose que hardware.c, pour les barrières d'Android. */
#include <errno.h>
#include <poll.h>
int sync_wait(int fd, int ms) {
    struct pollfd p = { .fd = fd, .events = POLLIN };
    int n;
    do n = poll(&p, 1, ms); while (n < 0 && errno == EINTR);
    if (n > 0 && !(p.revents & (POLLERR | POLLNVAL))) return 0;
    if (n == 0) errno = ETIME;
    return -1;
}
int sync_merge(const char *name, int a, int b) { (void)name; (void)a; (void)b; errno = ENOSYS; return -1; }
