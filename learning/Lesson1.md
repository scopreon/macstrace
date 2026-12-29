# Lesson 1: System calls

**Goal:** know what a system call is, and what one looks like to the processor.

## Asking the kernel

A program on its own can calculate and use its own memory, and little else. Files, the network and the
screen belong to the **kernel**, the core of macOS. A **system call** is how a program asks the kernel
to do something for it.

**Registers** are a few dozen slots inside the processor, each holding one 64-bit number. To make a
call, a program fills some of them in. For `write(1, "one\n", 4)`:

| Register | Holds | Meaning |
|---|---|---|
| `x16` | 4 | which call: 4 is `write` |
| `x0` | 1 | first argument: standard output |
| `x1` | an address | second argument: where the text is |
| `x2` | 4 | third argument: how many bytes |

It then runs one instruction, `svc #0x80` ("supervisor call"). The processor switches to the kernel,
which does the work, then carries on at the program's next instruction.

The answer is in `x0`. A single bit, the **carry flag**, says whether the call failed. If it did, `x0`
holds an error number instead, such as 2 for "no such file".

## Stubs

You rarely write `svc` yourself. When you call `write`, you call a tiny function in Apple's
`libsystem_kernel` library, called a **stub**:

    mov  x16, #4        ; the number of write
    svc  #0x80          ; enter the kernel
    b.lo done           ; carry clear: success
    ...                 ; otherwise set errno and return -1

These stubs are what macstrace patches.

## In the code

Near the top of `src/main.rs`:

```rust
const SVC: u32 = 0xd400_1001; // svc #0x80
const BRK: u32 = 0xd420_0000; // brk #0
const CARRY: u32 = 1 << 29;   // set in cpsr when a syscall fails
```

Instructions are numbers in memory, 4 bytes each on Apple Silicon, hence `u32`. So finding every system
call means searching for one number, and placing a breakpoint means writing another over it. `1 << 29`
picks out bit 29 of `cpsr`, the register where the processor keeps its flags.

## Try it

Read `code/raw.c`. It writes twice, once through the stub and once with its own `svc`.

    target/debug/macstrace -e write target/learning/raw

Both `one` and `two` are printed, but the trace shows only one `write`.

## Questions

1. Why is the second `write` missing? Is its `svc` in the file on disk, or created when the program
   runs? Check with `otool -tv target/learning/raw | grep svc`.
2. In `raw.c`, change the file descriptor from 1 to 99, which is not open, and add `return fd;` to the
   end of `main`. Run `make learning`, run `target/learning/raw`, then `echo $?`. What does the number
   mean? (Look in `man errno`.)
3. If you call `write(99, ...)` normally, it returns -1 and puts the error in `errno`. The kernel did
   neither. What did?
