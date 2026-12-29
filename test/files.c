// Opening, reading and closing files, including one that does not exist.
// ARGS: -e open,read,close,exit
// EXPECT: open("/etc/hosts", O_RDONLY) = 3
// EXPECT: read(3, "##\n# Host Database
// EXPECT: close(3) = 0
// EXPECT: open("/no/such/file", O_RDONLY) = -1 ENOENT (No such file or directory)
// EXPECT: +++ exited with 7 +++
#include <fcntl.h>
#include <unistd.h>

int main(void) {
    char buffer[64];
    int fd = open("/etc/hosts", O_RDONLY);
    read(fd, buffer, sizeof buffer);
    close(fd);
    open("/no/such/file", O_RDONLY);
    return 7;
}
