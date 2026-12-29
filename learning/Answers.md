# Answers

Outputs are from macOS 27 on Apple Silicon. Your addresses and timings will differ.

## Lesson 1

1. macstrace only patches `dyld` and `libsystem_kernel`. This `svc` is in the program's own code, where it
   never looks. It is in the file on disk: `clang` turned the assembly into machine code, and `otool` finds
   it. It could be patched, but nearly every program uses the stubs, so two places catch nearly everything.
2. It exits with 9, which is `EBADF`, "bad file descriptor". With no stub to translate it, you get the raw
   error number from `x0`.
3. The stub. After the `svc` it checks the carry flag. If set, it stores `x0` in `errno` and returns -1.

## Lesson 2

1. Step 2, `task_for_pid`. Running `/bin/ls` is harmless and something you do all the time. Controlling it
   is not: Apple's programs can have special privileges, and whoever controlled one could borrow them. The
   copy without the entitlement fails at the same step.
2. It would run while we were still setting up. We would miss its first calls, and might patch code while a
   thread was running it. A short program could finish before we started.
3. It kills it. A half-patched program would hit breakpoints that nobody answers. It doesn't wait because
   one of the program's threads may be stopped, waiting for a reply that is never coming. That releases when
   macstrace exits, so waiting first would hang forever. This was a real bug.

## Lesson 3

1. It looks up the thread's `pc` in `breakpoints`, the set of addresses it patched. This one isn't there, so
   it replies `KERN_FAILURE`. The kernel turns the exception into `SIGTRAP`, which kills the program.
2. The first is the patched `svc` in the `write` stub, for example `0x182488834`. The second is
   `0x200000000004`, the `brk` in the trampoline.
3. `0x11` is 17, `SIGSTOP`, caused by attaching with ptrace. `0x13` is 19, `SIGCONT`, sent by macstrace to
   unfreeze the program. `signal` hides both, using `starting`.
4. That thread would stay stopped forever.

## Lesson 4

1. The second: `d4001001` (`svc #0x80`) becomes `d4200000` (`brk #0`).
2. The changes were to a private copy, which went when that process exited. The original never changed.
3. The code has already been patched. `write_code` makes pages briefly non-executable, and by then other
   threads may be running, so one could crash. At the first patch the program has only one thread, and it is
   stopped.
4. Yes, `peek` does. It could also ask the kernel whether it is being debugged.

## Lesson 5

1. About 150 times: 94 ns became about 14,700 ns on our machine. Each call stops the thread twice. Each
   time, the kernel sends macstrace a message, macstrace wakes, reads the registers, writes them and
   replies, and the thread wakes again.
2. The breakpoint is hit whether or not we want to print the call, and every system call takes both stops.
   Calls you filter out still need the second one, in case they have to be restarted (lesson 7).
3. We overwrite it. If the stub were keeping something there, we would destroy it.
4. The thread would go back to the `brk`, not past it, and make the same call again, forever.

## Lesson 6

1. `str hex`. It shows `chflags("/no/such/file", 0x8000) = -1 ENOENT (No such file or directory)`. `0x8000`
   is `UF_HIDDEN`.
2. Whatever happened to be in `x2` and `x3`. macstrace can't tell that they aren't arguments.
3. `read` can return less than was asked for. The rest of the buffer wasn't filled in, so holds old data.
4. If it succeeds it never returns, and the memory holding its arguments is gone.

## Lesson 7

1. `test/fork.c`. The parent was in `wait` when the child's `SIGCHLD` arrived. `wait` failed with `EINTR`,
   so the program never learned the child's exit status, and didn't write `waited`.
2. The child has a new thread, which has no entry in the table, so we wouldn't know where to send it. A
   register is copied by `fork` along with everything else.
3. A signal with no handler, arriving while the program computes, puts the thread in the set. A later signal
   with a handler could then interrupt a call for real, but we would restart it. The program would never
   see the `EINTR` it was relying on. In the test, it hangs.
4. One way is to ptrace each child too, so that its execs are reported as the main program's are. Part C of
   the assignment is about a related problem.
