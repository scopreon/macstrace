# Assignment: extending macstrace

Do the seven lessons first. The assignment is marked out of 100. As a rough guide, allow a few hours each
for parts A and B, and longer for part C.

Work on a branch: `git switch -c assignment`. `make test` must still pass at the end of every part.

## Part A: Teach it new calls (20 marks)

Choose three calls marked `?` in `src/syscalls.txt` that ordinary programs can make.

- Work out their arguments from their `man` pages, and fill in their kinds. *(6)*
- For each, add a program to `test/` with `ARGS` and `EXPECT` comments, as the others have. *(9)*
- Add one new argument **kind** that prints something more readable than a number, such as the flags of
  `chflags`. *(5)*

## Part B: A summary mode (30 marks)

Add a `-c` option which, instead of printing each call, prints a table when the program finishes:

    calls  errors  syscall
      412       3  open
      398       0  close

- Counts are correct with several threads. *(10)*
- `-c` works with `-e`, `-f` and `-o`. *(8)*
- It is sorted, most frequent first. *(4)*
- There is a test in `test/` for it. *(4)*
- The change is small, and fits the existing code. *(4)*

**Hint:** `syscall_returned` sees every call finish and knows whether it failed. Then decide what to do about
calls that never return.

## Part C: Follow spawned children (30 marks)

Many Mac programs start others with `posix_spawn`, which macstrace doesn't follow. Make `-f` trace them.

This is a research problem, and there is no model answer. A well-explained partial solution earns most of
the marks.

- Explain why spawned children are not traced now, although they start with the same exception port as a
  forked child. *(5)*
- Design a solution, and identify its race conditions. *(10)*
- Implement it for children that are not Apple programs. *(10)*
- Children that can't be traced still run normally. *(5)*

**Hints:** when does macstrace learn the child's pid? What might the child have done by then? What do the
flags in the attributes argument of `posix_spawn` control, and who could change them?

## Part D: Written questions (20 marks)

About a page in total.

1. macstrace tries not to change the behaviour of the program it traces. Give two ways in which it still
   does, or could. *(6)*
2. Compare macstrace's approach with `ptrace` on Linux, where the kernel can stop a process at every system
   call. What does each make easy or hard? *(7)*
3. macOS requires an entitlement and approval before one program can control another. What attack does that
   prevent? What does it cost developers? *(7)*

## Marking yourself

| Marks | Meaning |
|---|---|
| 70+ | You could maintain this project |
| 50-69 | You understand how it works; revisit the lessons behind the parts you missed |
| Under 50 | Go back over lessons 4, 5 and 7 |
