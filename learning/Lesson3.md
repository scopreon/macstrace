# Lesson 3: Exceptions

**Goal:** know what happens between a thread hitting a breakpoint and macstrace finding out.

## What an exception is

`brk` is an instruction the processor refuses to carry on past. It stops and hands control to the
kernel, which calls this an **exception**. (It is unrelated to exceptions in languages like Java.)

The kernel suspends that one thread, looks up the task's **exception port**, and sends a message to it.
The thread then waits for a reply. The task's other threads keep running.

## Ports and rights

A Mach port is a queue of messages. You can't touch a port directly; you hold **rights** to it:

- a **receive right** lets you take messages out. Exactly one task holds it.
- a **send right** lets you put messages in. Many tasks can hold one.

`ExceptionPort::new` in `src/mach.rs` creates a port, keeps the receive right, and gives the traced task
a send right:

```rust
mach_port_allocate(own, MACH_PORT_RIGHT_RECEIVE, &mut port)
mach_port_insert_right(own, port, port, MACH_MSG_TYPE_MAKE_SEND)
task_set_exception_ports(task.0, mask, port, behavior, ARM_THREAD_STATE64)
```

`mask` says which exceptions we want: breakpoints, and "software" ones, which is how ptrace reports
signals.

## Knowing when everything has finished

macstrace then gives up its own send right, and asks for a *no senders* notification. From then on, the
only send rights belong to traced tasks. A forked child inherits one from its parent. When the last task
exits, the last send right goes, and the kernel sends us a message saying so. One message covers the
program and all its children, with no list of processes to maintain.

## Receiving a message

`next` calls `mach_msg`, which waits for a message and copies it into this:

```rust
#[repr(C, packed(4))]
struct Request {
    header: ...,       // includes where to send the reply
    body: ...,
    thread: ...,       // a port for the thread that stopped
    task: ...,         // a port for its task
    ndr: [u8; 8],      // describes the data format; we just copy it back
    exception: u32,    // which kind: 5 is software, 6 is breakpoint
    code_count: u32,
    code: [u64; 2],    // details, such as the address or the signal number
    trailer: [u8; 128],
}
```

`repr(C, packed(4))` makes Rust lay the fields out exactly as the kernel does, rather than reordering or
padding them. The bytes have to line up, because nothing checks them.

The message brings ports for the thread and the task, so macstrace never has to go looking for them.

## Replying

`reply` sends a message back, and its result decides what happens next:

- `KERN_SUCCESS`: "I dealt with it." The thread resumes.
- `KERN_FAILURE`: "Not mine." The exception takes its normal course, as if we weren't there.

## Try it

`code/trap.c` contains a breakpoint of its own:

    target/debug/macstrace -e write target/learning/trap

Next, watch the messages arrive. In `run` in `src/main.rs`, just before `exception.reply(handled)?;`, add:

```rust
eprintln!("exception {} code {:#x}", exception.kind, exception.code[1]);
```

Then:

    make learning
    target/debug/macstrace -e write target/learning/raw 2>&1 | grep -B2 -A1 'write('
    target/debug/macstrace -e exit target/learning/raw 2>&1 | grep 'exception 5'

Undo the change with `git restore src` when you have finished.

## Questions

1. How does macstrace know that the breakpoint in `trap.c` isn't one of its own? (See `breakpoint`.)
2. One `write` gives two breakpoint exceptions. What are the two addresses?
3. The two `exception 5` messages have codes `0x11` and `0x13`. Which signals are they, and who sent them?
   (`man signal` lists the numbers in decimal.)
4. What would happen if macstrace never replied?
