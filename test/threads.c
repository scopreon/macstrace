// Several threads making calls at the same time.
// ARGS: -e write
// EXPECT: write(1, "thread 0\n", 9) = 9
// EXPECT: write(1, "thread 1\n", 9) = 9
// EXPECT: write(1, "thread 2\n", 9) = 9
// EXPECT: write(1, "thread 3\n", 9) = 9
#include <pthread.h>
#include <stdio.h>
#include <unistd.h>

static void *run(void *number) {
    char line[16];
    int length = snprintf(line, sizeof line, "thread %ld\n", (long)number);
    write(1, line, length);
    return NULL;
}

int main(void) {
    pthread_t threads[4];
    for (long i = 0; i < 4; i++) pthread_create(&threads[i], NULL, run, (void *)i);
    for (int i = 0; i < 4; i++) pthread_join(threads[i], NULL);
    return 0;
}
