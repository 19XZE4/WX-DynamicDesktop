/* Makes time run SOAK_SPEED times as fast for every program it is preloaded into, Wine and
 * its server included. Clocks run faster and waits get shorter by the same factor, so the
 * app cannot tell. Built and used by soak.py. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <linux/futex.h>
#include <netdb.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

#define NS 1000000000LL
typedef int64_t ns;

static long (*real_syscall)(long, ...);
static double speed = 1;
/* Shared by all processes through the environment: when to speed up. Until then time is
 * normal, because Wine cannot start its desktop against sped-up deadlines. */
static ns wall0, mono0;

static ns to_ns(const struct timespec *t) { return t->tv_sec * NS + t->tv_nsec; }
static struct timespec from_ns(ns n) {
    if (n < 0) n = 0;
    return (struct timespec){ n / NS, n % NS };
}

__attribute__((constructor)) static void init(void) {
    if (real_syscall) return;
    real_syscall = dlsym(RTLD_NEXT, "syscall");
    const char *s = getenv("SOAK_SPEED"), *w = getenv("SOAK_WALL0"), *m = getenv("SOAK_MONO0");
    if (s && w && m) {
        speed = atof(s);
        wall0 = atoll(w);
        mono0 = atoll(m);
    }
}

static int wall(clockid_t id) { return id == CLOCK_REALTIME || id == CLOCK_REALTIME_COARSE; }
static int mono(clockid_t id) {
    return id == CLOCK_MONOTONIC || id == CLOCK_MONOTONIC_RAW || id == CLOCK_MONOTONIC_COARSE || id == CLOCK_BOOTTIME;
}
static ns fast(clockid_t id, ns now) {
    ns from = wall(id) ? wall0 : mono0;
    if ((!wall(id) && !mono(id)) || now < from) return now;
    return from + (ns)((now - from) * speed);
}
static ns slow(clockid_t id, ns then) {
    ns from = wall(id) ? wall0 : mono0;
    return then < from ? then : from + (ns)((then - from) / speed);
}
static double pace(void) {
    struct timespec t;
    real_syscall(SYS_clock_gettime, CLOCK_MONOTONIC, &t);
    return to_ns(&t) < mono0 ? 1 : speed;
}

int clock_gettime(clockid_t id, struct timespec *t) {
    init();
    int r = real_syscall(SYS_clock_gettime, id, t);
    if (!r) *t = from_ns(fast(id, to_ns(t)));
    return r;
}
int gettimeofday(struct timeval *t, void *zone) {
    struct timespec s;
    (void)zone;
    clock_gettime(CLOCK_REALTIME, &s);
    *t = (struct timeval){ s.tv_sec, s.tv_nsec / 1000 };
    return 0;
}
time_t time(time_t *out) {
    struct timespec s;
    clock_gettime(CLOCK_REALTIME, &s);
    if (out) *out = s.tv_sec;
    return s.tv_sec;
}

static struct timespec *shorter(const struct timespec *t, struct timespec *out) {
    if (!t) return NULL;
    *out = from_ns((ns)(to_ns(t) / pace()));
    return out;
}
static struct timespec *of_ms(int ms, struct timespec *out) {
    if (ms < 0) return NULL;
    *out = from_ns((ns)(ms * 1000000.0 / pace()));
    return out;
}
int nanosleep(const struct timespec *t, struct timespec *left) {
    struct timespec s;
    init();
    return real_syscall(SYS_nanosleep, shorter(t, &s), left);
}
int usleep(useconds_t us) {
    struct timespec s = from_ns(us * 1000LL);
    return nanosleep(&s, NULL);
}
int epoll_pwait2(int fd, struct epoll_event *e, int n, const struct timespec *t, const sigset_t *m) {
    struct timespec s;
    init();
    return real_syscall(SYS_epoll_pwait2, fd, e, n, shorter(t, &s), m, 8);
}
int epoll_wait(int fd, struct epoll_event *e, int n, int ms) {
    struct timespec s;
    init();
    return real_syscall(SYS_epoll_pwait2, fd, e, n, of_ms(ms, &s), NULL, 8);
}
int epoll_pwait(int fd, struct epoll_event *e, int n, int ms, const sigset_t *m) {
    struct timespec s;
    init();
    return real_syscall(SYS_epoll_pwait2, fd, e, n, of_ms(ms, &s), m, 8);
}
int poll(struct pollfd *f, nfds_t n, int ms) {
    struct timespec s;
    init();
    return real_syscall(SYS_ppoll, f, n, of_ms(ms, &s), NULL, 8);
}
int select(int n, fd_set *r, fd_set *w, fd_set *e, struct timeval *t) {
    struct timespec s;
    init();
    if (t) s = from_ns((ns)((t->tv_sec * NS + t->tv_usec * 1000LL) / pace()));
    return real_syscall(SYS_pselect6, n, r, w, e, t ? &s : NULL, NULL);
}

/* Wine waits on futexes with syscall() directly. */
long syscall(long number, ...) {
    long a[6];
    va_list args;
    va_start(args, number);
    for (int i = 0; i < 6; i++) a[i] = va_arg(args, long);
    va_end(args);
    init();
    struct timespec s;
    if (number == SYS_futex && a[3]) {
        int op = a[1] & FUTEX_CMD_MASK;
        const struct timespec *t = (const struct timespec *)a[3];
        if (op == FUTEX_WAIT) a[3] = (long)shorter(t, &s);
        else if (op == FUTEX_WAIT_BITSET) {
            s = from_ns(slow(a[1] & FUTEX_CLOCK_REALTIME ? CLOCK_REALTIME : CLOCK_MONOTONIC, to_ns(t)));
            a[3] = (long)&s;
        }
    } else if (number == SYS_clock_gettime) {
        return clock_gettime(a[0], (struct timespec *)a[1]);
    }
    return real_syscall(number, a[0], a[1], a[2], a[3], a[4], a[5]);
}
int pthread_cond_timedwait(pthread_cond_t *c, pthread_mutex_t *m, const struct timespec *t) {
    static int (*real)(pthread_cond_t *, pthread_mutex_t *, const struct timespec *);
    init();
    if (!real) real = dlsym(RTLD_NEXT, "pthread_cond_timedwait");
    struct timespec s = from_ns(slow(CLOCK_REALTIME, to_ns(t)));
    return real(c, m, &s);
}

/* The forecast comes from soak.py instead of the internet. */
int getaddrinfo(const char *name, const char *service, const struct addrinfo *hints, struct addrinfo **out) {
    static int (*real)(const char *, const char *, const struct addrinfo *, struct addrinfo **);
    if (!real) real = dlsym(RTLD_NEXT, "getaddrinfo");
    if (getenv("SOAK_PORT") && name && strstr(name, "open-meteo.com")) name = "127.0.0.1";
    return real(name, service, hints, out);
}
int connect(int fd, const struct sockaddr *to, socklen_t size) {
    const char *port = getenv("SOAK_PORT");
    struct sockaddr_in changed;
    init();
    if (port && to->sa_family == AF_INET && ((const struct sockaddr_in *)to)->sin_port == htons(443)) {
        changed = *(const struct sockaddr_in *)to;
        changed.sin_port = htons(atoi(port));
        to = (struct sockaddr *)&changed;
    }
    return real_syscall(SYS_connect, fd, to, size);
}
