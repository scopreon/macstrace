# Learning how macstrace works

A self-paced course that takes you through the code piece by piece. You need to know a little C or
Rust. You don't need to know anything about kernels, assembly or debuggers.

| Lesson | Topic | Code |
|---|---|---|
| [1](Lesson1.md) | System calls: what we are trying to catch | constants in `main.rs` |
| [2](Lesson2.md) | Taking control of another program | `spawn_suspended`, `attach` |
| [3](Lesson3.md) | Exceptions: how a stopped thread tells us | `ExceptionPort` |
| [4](Lesson4.md) | Patching code in memory | `install`, `patch`, `write_code` |
| [5](Lesson5.md) | The main loop and the trampoline | `run`, `breakpoint` |
| [6](Lesson6.md) | Decoding: from numbers to readable text | `syscalls.rs` |
| [7](Lesson7.md) | The hard parts: signals, forks and execs | `signal` |

Then do the [assignment](Assignment.md). [Answers.md](Answers.md) covers the lesson questions; try them
yourself first.

## Before you start

Run every command from the top of the repository. This builds macstrace and the lesson programs:

    make learning

macOS may ask you to approve macstrace controlling another process. That is expected.

Some exercises ask you to change macstrace. Commit your work first, so that you can undo a change with
`git restore src`, and run `make learning` again after each change.
