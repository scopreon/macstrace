# Lesson 7: The hard parts

**Goal:** know what signals, forks and execs do to a tracer.

## Signals

A **signal** is a small interruption sent to a process: `SIGINT` when you press Ctrl-C, `SIGCHLD` when a
child exits. A program can ignore it, die from it, or run a function called a **handler**.

Because we attached with ptrace, the kernel tells us about each signal before delivering it. `signal` in
`src/main.rs` prints it, then passes it on with `PT_THUPDATE`.

A handler can run while a call is unfinished, and make calls of its own. The most recent call to start is
the first to finish, so each thread has a **stack** of `Pending` calls, not just one.

## Interrupted calls

Suppose a program is waiting in `read` when a signal arrives:

- If it has a handler, the handler runs, and `read` may fail with `EINTR`, "interrupted".
- If it ignores the signal, nothing happens, and `read` carries on waiting.

Being ptraced breaks the second case. The kernel wakes the thread to tell us about the signal, and the
call fails with `EINTR` anyway. The program sees an error it would never normally see. A tracer mustn't
change what it is watching, so macstrace repairs this:

1. When a signal arrives, `has_handler` asks the kernel whether the program has a handler for it.
2. If not, the thread goes in the `undisturbed` set.
3. If that thread's call then fails with `EINTR`, it is sent round the trampoline again, instead of back
   to the program.

By then the kernel has overwritten `x0` and `x1`, so `breakpoint` puts back copies saved at entry in `x14`
and `x15`.

## Forks

`fork` copies a process. The child gets a copy of the memory, including our breakpoints and trampoline,
and inherits the exception port. So its breakpoints reach us without any extra work. The child even starts
in the right place: it is "returning" from `fork`, inside the trampoline, with a copy of `x17` telling us
where to send it.

We must handle them even without `-f`. The breakpoints are there, and if nobody answered, the child would
die.

## Execs

`exec` replaces the program running in a process with another. The memory is thrown away, and our
breakpoints with it. ptrace tells us by sending `SIGTRAP`, before the new program runs, and `signal` calls
`install` to start again from lesson 4.

An ordinary breakpoint also ends up as a `SIGTRAP`. To tell them apart, macstrace checks whether its
trampoline is still there. After an exec it isn't.

Only the main program is ptraced. When a child execs, nobody tells us, so it runs on untraced.

## Try it

    target/debug/macstrace -f -e fork,write,exit target/test/fork

Now break it, to see why the repair matters. In `breakpoint` in `src/main.rs`, change

```rust
if self.undisturbed.remove(&exception.thread) && interrupted {
```

to

```rust
if false && interrupted {
```

and run `make test`. Read the source of the test that fails. Undo it with `git restore src`.

## Questions

1. Which test fails, and what happened to the program in it?
2. We keep the return address in `x17`. If we kept it in a table in macstrace, filed by thread, what would
   go wrong when a program forks?
3. `signal` *removes* a thread from `undisturbed` when the signal does have a handler. What could go wrong
   without that? (`test/interrupt.c` tests it.)
4. How could macstrace follow children after they exec?
