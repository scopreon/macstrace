// A signal handler making a call, then death by signal.
// ARGS: -e write
// EXPECT: --- SIGUSR1 ---
// EXPECT: write(1, "handler\n", 8) = 8
// EXPECT: --- SIGTERM ---
// EXPECT: +++ killed by SIGTERM +++
#include <signal.h>
#include <unistd.h>

static void handler(int signal) {
    (void)signal;
    write(1, "handler\n", 8);
}

int main(void) {
    signal(SIGUSR1, handler);
    kill(getpid(), SIGUSR1);
    kill(getpid(), SIGTERM);
    return 0;
}
