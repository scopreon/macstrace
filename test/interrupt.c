// An ignored signal while computing must not hide a later one that really does interrupt a call.
// ARGS: -e setitimer,write
// EXPECT: --- SIGCHLD ---
// EXPECT: --- SIGALRM ---
// EXPECT: write(1, "interrupted\n", 12) = 12
#include <errno.h>
#include <mach/mach_time.h>
#include <signal.h>
#include <sys/time.h>
#include <unistd.h>

static void handler(int signal) { (void)signal; }

int main(void) {
    struct sigaction action = {.sa_handler = handler}; // without SA_RESTART
    struct itimerval timer = {.it_value.tv_sec = 1};
    char byte;
    int ends[2];
    pipe(ends);
    sigaction(SIGALRM, &action, NULL);
    if (fork() == 0) {
        usleep(200000);
        _exit(0);
    }
    setitimer(ITIMER_REAL, &timer, NULL);

    // Compute, without making any calls, until after the child has exited.
    mach_timebase_info_data_t base;
    mach_timebase_info(&base);
    uint64_t end = mach_absolute_time() + 500000000ull * base.denom / base.numer;
    while (mach_absolute_time() < end) {}

    if (read(ends[0], &byte, 1) == -1 && errno == EINTR) write(1, "interrupted\n", 12);
    return 0;
}
