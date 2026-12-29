# Lesson 4: Patching

**Goal:** know how macstrace rewrites another program's code, without affecting any other program.

## Pages and protection

Memory is managed in **pages**, 16 KB each on Apple Silicon. Every page has permissions: read, write and
execute. Code pages are normally readable and executable but not writable, so that a bug or an attacker
can't change what a program does.

## Shared libraries

Nearly every program uses the same system libraries. Loading a copy for each would waste memory, so
macOS keeps one copy, the **shared cache**, and maps the same physical memory into every process. It is
at the same address in all of them until you reboot.

That is convenient, because macstrace can find `libsystem_kernel` in the target just by looking at where
it is in itself (`stub_code` in `src/mach.rs`). It is also a danger: changing it carelessly would change
it for everyone.

The answer is **copy on write**. We ask for a private copy, and the kernel copies a page the first time
we write to it. Everyone else keeps the original.

## Writing the code

`write_code` in `src/mach.rs`:

```rust
let writable = VM_PROT_READ | VM_PROT_WRITE | VM_PROT_COPY;
mach_vm_protect(self.0, start, size, 0, writable)
mach_vm_write(self.0, address, code.as_ptr() as usize, len as u32)
mach_vm_protect(self.0, start, size, 0, VM_PROT_READ | VM_PROT_EXECUTE)
```

Make it writable, with a private copy; write; make it executable again. Permissions apply to whole pages,
so `start` and `size` are first rounded out to page boundaries.

## Finding the calls

`patch` in `src/main.rs` reads the code, swaps each `svc`, remembers where it was, and writes it back:

```rust
*instruction = BRK;
self.breakpoints.insert(range.start + i as u64 * 4);
```

There is no need to understand the code in between. Every instruction is 4 bytes and starts on a 4-byte
boundary, so we can step through them like an array.

## Why it happens in two steps

A new process has only two things mapped: its own executable, and `dyld`, the program that loads
libraries. The shared cache isn't there yet, so trying to patch it fails.

- `install` runs at launch. It adds the trampoline (lesson 5) and patches `dyld`, which it finds by
  asking what code the first thread is about to run.
- `dyld` then maps the shared cache using a system call, `shared_region_check_np`. Since `dyld` is
  patched, we see that call return, and patch the libraries at that moment.

## Try it

`code/peek.c` prints the first four instructions of its own `write` stub. Run it on its own, then traced:

    target/learning/peek
    target/debug/macstrace -e exit target/learning/peek
    target/learning/peek

## Questions

1. Which line differs when traced, and what are the two values?
2. Why is the third run back to normal, although macstrace never undid its changes?
3. Why does `patch` return early if there is no `svc` in the code? (Think about what `write_code` does to
   the pages, and about other threads.)
4. Could a program use this to detect that it is being traced?
