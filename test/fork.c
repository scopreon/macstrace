// Following a forked child. Its SIGCHLD must not interrupt the parent's wait.
// ARGS: -f -e write,exit
// EXPECT: ] write(1, "child\n", 6) = 6
// EXPECT: ] exit(3) = ?
// EXPECT: --- SIGCHLD ---
// EXPECT: write(1, "waited\n", 7) = 7
#include <sys/wait.h>
#include <unistd.h>

int main(void) {
    if (fork() == 0) {
        usleep(100000); // so that the parent is waiting when we exit
        write(1, "child\n", 6);
        _exit(3);
    }
    int status;
    if (wait(&status) > 0 && WEXITSTATUS(status) == 3) write(1, "waited\n", 7);
    return 0;
}
