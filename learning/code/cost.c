// Lesson 5: measures the average time taken by a very cheap system call.
#include <stdio.h>
#include <time.h>
#include <unistd.h>

#define CALLS 20000

int main(void) {
    uint64_t start = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    for (int i = 0; i < CALLS; i++) getppid();
    uint64_t end = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    printf("%llu ns per call\n", (end - start) / CALLS);
    return 0;
}
