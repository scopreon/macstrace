// Lesson 1: writes twice, once through the stub and once with its own svc.
#include <unistd.h>

int main(void) {
    write(1, "one\n", 4);

    register long number asm("x16") = 4;            // 4 is write
    register long fd     asm("x0")  = 1;            // stdout
    register const char *text asm("x1") = "two\n";
    register long length asm("x2")  = 4;
    asm volatile("svc #0x80" : "+r"(fd) : "r"(number), "r"(text), "r"(length) : "memory", "cc");
}
