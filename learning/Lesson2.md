# Lesson 2: Taking control

**Goal:** know how one program gets permission to control another, and why the order matters.

We must get in before the program has run anything, and macOS must let us touch its memory.

## 1. Start it frozen

`spawn_suspended` in `src/main.rs`:

```rust
libc::posix_spawnattr_setflags(&mut attributes, libc::POSIX_SPAWN_START_SUSPENDED as i16);
libc::posix_spawnp(&mut pid, argv[0], ...)
```

The flag tells the kernel to load the program but not run its first instruction. We get back a **pid**,
the number that identifies the process.

## 2. Get the task port

`attach` in `src/main.rs`:

```rust
let task = Task::for_pid(pid)
```

A pid is only a name, and knowing it gives you no power. macOS is built on a kernel called **Mach**,
which calls a process's memory and threads a **task**. A **port** is a handle that the kernel gives you
for something, a bit like a file descriptor. With a task's port you can read and write its memory and
control its threads.

That is a lot of power, so this is where macOS is strict. macstrace needs:

- the **debugger entitlement**, a permission written into its code signature (`debugger.entitlements`)
- **your approval**, given in the popup
- a target that is not protected. System Integrity Protection (SIP) refuses Apple's own programs.

## 3. Ask to hear about breakpoints

```rust
let port = ExceptionPort::new(task)?;
```

"When a thread in that task hits a breakpoint, send me a message." This is lesson 3.

## 4. Attach with ptrace

```rust
libc::ptrace(libc::PT_ATTACHEXC, pid, null_mut(), 0)
```

`ptrace` is the older Unix debugging call. We need it for two things:

- **Running modified code.** Apple Silicon checks code against its signature, and normally kills a
  program whose code has changed. Being debugged lifts that.
- **Hearing about signals and execs**, which arrive on the same port as the breakpoints.

## 5. Patch, then let go

`trace` in `src/main.rs`:

```rust
tracer.install(task, task.first_thread()?)?;
libc::kill(pid, libc::SIGCONT);
tracer.run(&port)
```

Despite its name, `kill` just sends a signal, and `SIGCONT` means "continue".

## Try it

    target/debug/macstrace target/learning/raw 2>&1 | head -5
    target/debug/macstrace /bin/ls

The first shows calls made long before `main`. We only see them because we got in first.

Now make a copy of macstrace without the entitlement, and try to use it:

    cp target/debug/macstrace target/learning/unsigned
    codesign --sign - --force target/learning/unsigned
    target/learning/unsigned target/learning/raw

## Questions

1. Which of the five steps fails for `/bin/ls`? Why does Apple block it there, not at step 1?
2. What would go wrong if we started the program normally, without freezing it?
3. In `trace`, what does macstrace do to the program if attaching or tracing fails, and why does it
   then not wait for the program to finish? (Read the comment.)
