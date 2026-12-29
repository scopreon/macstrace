// Lesson 3: hits a breakpoint of its own, which macstrace did not place.
#include <unistd.h>

int main(void) {
    write(1, "before\n", 7);
    __builtin_debugtrap(); // a brk instruction
    write(1, "after\n", 6);
    return 0;
}
