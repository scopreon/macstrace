# Lesson 6: Decoding

**Goal:** know how eight raw numbers become `open("/etc/hosts", O_RDONLY) = 3`, and teach macstrace a new
call.

## The table

A number like 5 means nothing without knowing that it is `open`, and that its arguments are a path, some
flags and a mode. `src/syscalls.txt` says so, one call per line:

    5 open str oflags mode

The number, the name, then the **kind** of each argument. `include_str!` puts the file inside macstrace
when it is compiled. A `?` means nobody has filled the kinds in yet.

## Formatting

`Syscall::format` in `src/syscalls.rs` goes through the kinds and turns each number into text. Many are
simple: `hex` prints hexadecimal, `ptr` prints an address or `NULL`.

**Flags** pack several yes/no options into one number, one bit each. The `flags` function tests each known
bit and joins the names with `|`. Anything left over is printed in hex, so nothing is hidden.

**Strings** are harder. The register holds only the address of the text, and it is an address in *the
other program's* memory. The same address in macstrace is something else entirely. `Task::read` asks the
kernel to copy it across, using the task port from lesson 2.

C strings don't say how long they are; they end at a zero byte. `read_string` therefore reads up to the
end of the current page, and only goes on to the next if it hasn't found the end.

**Structures**, like `stat`, are read whole and picked apart field by field.

## Inputs and outputs

When `read(3, buffer, 64)` starts, the buffer is empty. The kernel fills it in. So calls with an output
argument (`rbuf`, `rbytes` or `stat`) are formatted twice: at entry, showing just the address, and again
at exit, showing the contents. Look at how `ret` is used in `format`.

## Results

On failure `x0` is an error number. `format_error` finds its name, such as `ENOENT`, and asks the C library
for the description.

## Try it

`code/flags.c` makes a call that macstrace doesn't know the kinds for:

    target/debug/macstrace -e chflags target/learning/flags

Find `chflags` in `src/syscalls.txt`. From `man chflags`, its arguments are a path and some flags. Replace
the `?` with suitable kinds, then:

    make learning
    target/debug/macstrace -e chflags target/learning/flags

## Questions

1. What did you replace the `?` with, and what does the line show now?
2. The unknown version prints four arguments, although `chflags` takes only two. What are the other two?
3. Why does `read` show its buffer according to the *returned* length, not the length asked for?
4. Why is `execve` formatted at entry, rather than waiting until it returns? (Lesson 7 has a hint.)
