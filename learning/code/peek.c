// Lesson 4: prints the first instructions of its own write stub.
#include <stdint.h>
#include <stdio.h>
#include <unistd.h>

int main(void) {
    const uint32_t *code = (const uint32_t *)write;
    for (int i = 0; i < 4; i++) printf("%p  %08x\n", (void *)&code[i], code[i]);
    return 0;
}
