# Lesson 5: The main loop and the trampoline

**Goal:** follow one system call all the way through macstrace.

## The problem

Every `svc` in the stubs is now a `brk`. The thread stops as we wanted, but the program still needs its
call made, and the instruction that made it is gone.

The usual debugger answer is to put the `svc` back, run just that one instruction, then replace the
breakpoint. With several threads, another could run through while the `svc` is back, and be missed.

## The trampoline

macstrace never puts the `svc` back. It adds a page to the program with spare ones:

```rust
const TRAMPOLINE: u64 = 0x2000_0000_0000;
const TRAMPOLINE_CODE: [u32; 4] = [SVC, BRK, SVC, RET_X17];
```

    TRACED_CALL    svc #0x80    ; make the real call
    TRACED_RETURN  brk #0       ; stop again
    MACH_TRAP      svc #0x80    ; make the real call
                   ret x17      ; go straight back

Threads can share it, because it holds no data. Everything that differs is in registers, and each thread
has its own.

## The loop

`run` in `src/main.rs` waits for an exception, deals with it, and replies. `breakpoint` handles ours. It
reads the thread's registers, and `pc`, the **program counter**, says where the thread stopped.

**Entry.** The thread stopped at a patched stub:

```rust
state.__x[17] = state.__pc + 4;          // where to go back to
...
self.syscall_entered(...)                // note the arguments
state.__pc = TRACED_CALL;                // go to the trampoline
```

`+ 4` is the instruction after the `svc`. The call's own registers are left alone, so when the thread runs
the trampoline's `svc`, the kernel sees exactly what it would have seen.

**Exit.** The thread stopped at `TRACED_RETURN`:

```rust
let value = state.__x[0];
let failed = state.__cpsr & CARRY != 0;
...
self.syscall_returned(exception, value, failed)?;   // print the line
state.__pc = state.__x[17];                         // go back to the stub
```

The stub then checks the carry flag as usual, and never knows.

Changing `state` only changes our copy. `set_state` puts it into the thread.

## Remembering the call

The arguments arrive at entry and the result at exit, with other threads' calls in between. So
`syscall_entered` saves a `Pending`, filed under the thread, and `syscall_returned` takes it back.

## Mach traps

macOS has a second family of kernel calls, **Mach traps**, used for ports and messages. They use `svc`
too, but with negative numbers in `x16`. macstrace doesn't show them, so it has no need to stop when they
return, and sends them to the second half of the trampoline.

## Try it

`code/cost.c` times a very cheap system call:

    target/learning/cost
    target/debug/macstrace -o /dev/null -e getppid target/learning/cost
    target/debug/macstrace -e exit target/learning/cost

## Questions

1. Roughly how many times slower is a traced call? Where does the time go?
2. The third run doesn't show `getppid` at all. Why is it as slow as the second?
3. Why must `x17` be a register that the stubs don't use?
4. What would happen if we set `x17` to `state.__pc` instead of `state.__pc + 4`?
