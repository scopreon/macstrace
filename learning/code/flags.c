// Lesson 6: makes a call whose signature macstrace does not know yet.
#include <sys/stat.h>
#include <unistd.h>

int main(void) {
    chflags("/no/such/file", UF_HIDDEN);
    return 0;
}
