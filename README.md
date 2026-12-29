# macstrace

strace for macOS on Apple Silicon: runs a program and prints every system call it makes, with its
arguments and result. Useful for seeing which files a program opens, why it fails, or what it is
waiting for.

```
$ cargo run -- -e open,read ./program
open("/etc/hosts", O_RDONLY) = 3
read(3, "##\n# Host Database\n#\n# localhost"..., 64) = 64
open("/no/such/file", O_RDONLY) = -1 ENOENT (No such file or directory)
+++ exited with 0 +++
```

    macstrace [-f] [-e syscall,...] [-o file] command [args...]

    -f  also trace forked children (until they exec)
    -e  only trace these syscalls
    -o  write the trace to a file instead of stderr

## Signing

Controlling another process needs the debugger entitlement. `cargo run` signs the binary first (see
`sign-and-run.sh`). To sign an installed copy yourself:

    codesign -s - -f --entitlements debugger.entitlements path/to/macstrace

macOS may also ask you to authorise it.

## How it works

### The problem

A program asks the kernel to do something by making a system call. On Apple Silicon it puts the
syscall's number in register `x16` and its arguments in `x0`-`x7`, then runs the instruction
`svc #0x80`. The kernel does the work and resumes the program at the next instruction, with the
result in `x0`. If the call failed, the carry flag is set and `x0` holds the error number instead.

Linux can stop a process at each of these points for a tracer. macOS cannot, and its alternatives,
DTrace and kdebug, need root. So macstrace works like a debugger, using breakpoints.

Programs rarely contain `svc` themselves. They call small functions, or stubs, in
`libsystem_kernel`, such as this one for `read`:

    mov  x16, #3        ; the number of read
    svc  #0x80          ; enter the kernel
    b.lo done           ; carry clear: success
    ...                 ; otherwise set errno and return -1

`dyld`, which loads a program's libraries, has its own copies. Putting a breakpoint on every `svc` in
those two places therefore catches nearly every syscall.

### Taking control

1. `posix_spawnp` starts the program suspended, before it has run any instructions.
2. `task_for_pid` gets its *task port*, a handle that allows reading and writing its memory and
   registers. This is the step that needs the debugger entitlement and your authorisation, and that
   SIP refuses for Apple's binaries.
3. macstrace creates a Mach port and sets it as the task's *exception port*. When a thread hits a
   breakpoint, the kernel suspends that thread and sends a message to this port. The thread stays
   stopped until macstrace replies. Other threads carry on running.
4. `ptrace(PT_ATTACHEXC)` attaches to it. This lets the program run modified code, which code signing
   would otherwise forbid, and makes signals and execs arrive on the same port.

### Placing the breakpoints

macstrace reads the stub code from the program's memory, replaces each `svc` with a breakpoint
instruction, `brk`, and writes it back. The libraries are shared between all processes, so it first
asks for a private copy of those pages (`VM_PROT_COPY`). No other process is affected.

This happens in two steps, because a new process has only its executable and `dyld` mapped:

- At launch, the mapping that the first thread is about to run, which is `dyld`, is patched.
- `dyld` maps the shared libraries by calling `shared_region_check_np`. When that call returns,
  `libsystem_kernel` and the shared copy of `dyld` are patched. They are at the same address in
  every process until reboot, so macstrace finds them by looking in its own memory.

### Following one syscall

With the `svc` gone, something else has to make the real syscall. A debugger would usually put the
original instruction back, step over it, and replace the breakpoint, but another thread could run
through the gap and be missed. Instead, macstrace adds a page of code, the *trampoline*, to the
program at a fixed address:

    svc #0x80           ; make the real syscall
    brk #0              ; stop again, now that it has returned

A `read` then goes like this:

1. The thread reaches the `brk` in the `read` stub and stops. macstrace receives a message.
2. It reads the thread's registers, looks up number 3 in the syscall table, and formats the
   arguments, reading any strings from the program's memory.
3. It saves the address after the stub's `svc` in `x17`, points the thread at the trampoline, and
   replies. The thread resumes and makes the real syscall.
4. When the kernel returns, the thread hits the trampoline's `brk` and stops again.
5. macstrace reads the result. The buffer that `read` filled now has something in it, so the
   arguments are formatted again to show its contents, and the line is printed.
6. It points the thread at the address in `x17`. The stub continues as if nothing had happened.

A line is only printed once its call returns, so a call that blocks appears when it finishes. If it
never does, it is shown as `<unfinished ...>` at the end.

The return address is kept in a register, not in macstrace, because registers follow the thread
everywhere: the child of a `fork` gets a copy, and signal handlers save and restore them. Stubs do
not use `x17`, nor the `x14` and `x15` mentioned below.

Mach traps, the kernel's other kind of call, also use `svc`, but with negative numbers. They are not
shown, so they take a second trampoline (`svc; ret x17`) that returns directly without stopping.

### Forks, execs and signals

**Forks.** A forked child inherits the patched memory, the trampoline and the exception port, so its
breakpoints arrive like any others. They have to be handled even without `-f`; they are just not
printed.

**Execs.** An exec replaces the program's memory, breakpoints included. For the main program, ptrace
reports each exec as a SIGTRAP, and macstrace patches the new program before it runs. It can tell this
from an ordinary trap because the trampoline is missing. Children are not ptraced, so they run
untraced after an exec. `posix_spawn` children are never patched to begin with.

**Signals.** ptrace reports each signal before it is delivered. macstrace prints it and passes it on.
A signal handler can make syscalls while it is interrupting another one, so each thread has a stack
of unfinished calls.

**Restarted calls.** Under ptrace, even a signal the program ignores makes a blocking syscall fail with
`EINTR`, which could change how the program behaves. When a signal arrives, macstrace checks whether
the program has a handler for it. If not, and the call fails with `EINTR`, the thread is sent round the
trampoline again. The result has overwritten the first two arguments by then, so they are restored from
copies kept in `x14` and `x15`.

### Finishing

Every traced process holds a right to send to the exception port. macstrace gives up its own, then asks
the kernel to tell it when there are no senders left. That one message means the program and all its
children have gone. macstrace then prints the exit status and exits with the same code, or 128 plus
the signal number if the program was killed.

### The code

| File | Contents |
|---|---|
| `src/main.rs` | Options, launching, and the tracing loop |
| `src/mach.rs` | Wrappers over the Mach calls: memory, threads and exceptions |
| `src/syscalls.rs` | Formatting of arguments, results and errors |
| `src/syscalls.txt` | The syscall table |

To learn it step by step, with exercises, see the course in [learning/](learning/README.md).

## Testing

    make test        # trace the programs in test/ and check the output
    make trace-fork  # trace test/fork.c and show everything
    cargo test       # unit tests for the formatting

Each `test/*.c` file says how it is traced (`ARGS`) and what the trace must contain (`EXPECT`). To add
a test, add a file.

## Limitations

- Apple's own binaries (`/bin/ls`) and hardened apps cannot be traced while SIP is on.
- Children started with `posix_spawn`, and forked children that exec, run untraced.
- macstrace only finishes once the program's background children have too, even untraced ones.
- Mach traps, and syscalls made outside `dyld` and `libsystem_kernel`, are not shown.
- Stopping the target with SIGSTOP has no effect while it is traced.
- Attaching to a running process is not supported.

## Adding a syscall signature

Each line of `src/syscalls.txt` is a number, a name and the kind of each argument:

    3 read fd rbuf size

A `?` means the signature is not known yet, and the first four arguments are shown raw. Replace it
with argument kinds, which are defined in `src/syscalls.rs`.
