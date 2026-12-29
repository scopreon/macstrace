// Everything together: a forked client sends a message to a server thread, which saves it to a file.
// The program then signals itself, and execs itself to read the file back.
// ARGS: -f -e open,read,write,close,unlink,bind,listen,connect,fork,kill,execve,exit
// EXPECT: listen(3, 1) = 0
// EXPECT: fork() =
// EXPECT: ] connect(4, {AF_INET, 127.0.0.1:
// EXPECT: ] write(4, "hello from the client", 21) = 21
// EXPECT: ] exit(0) = ?
// EXPECT: "hello from the client", 64) = 21
// EXPECT: open("/tmp/macstrace-test.txt", O_WRONLY|O_CREAT|O_TRUNC, 0600) =
// EXPECT: --- SIGCHLD ---
// EXPECT: --- SIGUSR1 ---
// EXPECT: write(1, "saved\n", 6) = 6
// EXPECT: "report"]
// EXPECT: open("/tmp/macstrace-test.txt", O_RDONLY) =
// EXPECT: write(1, "hello from the client", 21) = 21
// EXPECT: unlink("/tmp/macstrace-test.txt") = 0
// EXPECT: +++ exited with 0 +++
#include <arpa/inet.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>

#define SAVED "/tmp/macstrace-test.txt"

static int listener;

static void client(struct sockaddr_in address) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    connect(fd, (struct sockaddr *)&address, sizeof address);
    write(fd, "hello from the client", 21);
    _exit(0);
}

static void *server(void *unused) {
    char message[64];
    int connection = accept(listener, NULL, NULL);
    ssize_t length = read(connection, message, sizeof message);
    close(connection);

    int file = open(SAVED, O_WRONLY | O_CREAT | O_TRUNC, 0600);
    write(file, message, length);
    close(file);
    return unused;
}

static void on_saved(int signal) {
    (void)signal;
    write(1, "saved\n", 6);
}

static int report(void) {
    char message[64];
    int file = open(SAVED, O_RDONLY);
    ssize_t length = read(file, message, sizeof message);
    write(1, message, length);
    write(1, "\n", 1);
    unlink(SAVED);
    return length == 21 ? 0 : 1;
}

int main(int argc, char **argv) {
    if (argc > 1) return report();

    // Port 0 asks for any free port, and getsockname says which we got.
    struct sockaddr_in address = {.sin_family = AF_INET};
    socklen_t size = sizeof address;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    listener = socket(AF_INET, SOCK_STREAM, 0);
    bind(listener, (struct sockaddr *)&address, size);
    listen(listener, 1);
    getsockname(listener, (struct sockaddr *)&address, &size);

    if (fork() == 0) client(address);
    pthread_t thread;
    pthread_create(&thread, NULL, server, NULL);
    pthread_join(thread, NULL);
    wait(NULL);

    signal(SIGUSR1, on_saved);
    kill(getpid(), SIGUSR1);

    execv(argv[0], (char *[]){argv[0], "report", NULL});
    return 1;
}
