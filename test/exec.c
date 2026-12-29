// Still tracing after the program replaces itself, here with another copy of itself.
// ARGS: -e execve,write
// EXPECT: "again"]
// EXPECT: write(1, "after exec\n", 11) = 11
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc > 1) {
        write(1, "after exec\n", 11);
        return 0;
    }
    execv(argv[0], (char *[]){argv[0], "again", NULL});
    return 1;
}
