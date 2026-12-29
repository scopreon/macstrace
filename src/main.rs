//! strace for macOS on Apple Silicon.
//!
//! Every `svc` instruction in the target's syscall stubs is replaced by a breakpoint. When one is
//! hit we report the call and send the thread through a trampoline, which makes the real syscall
//! and then hits a second breakpoint so we can report the result.
//!
//! A new process has only its executable and dyld mapped, so we patch dyld first, then the shared
//! libraries once dyld has mapped them.

mod mach;
mod syscalls;

use mach::{Exception, ExceptionPort, Task, Thread, stub_code};
use mach2::exception_types::{EXC_BREAKPOINT, EXC_SOFT_SIGNAL, EXC_SOFTWARE};
use std::{
    collections::{HashMap, HashSet},
    ffi::CString,
    fs::File,
    io::{self, Write},
    ops::Range,
    ptr::null_mut,
};
use syscalls::{Syscall, format_error, format_result, format_signal};

const USAGE: &str = "usage: macstrace [-f] [-e syscall,...] [-o file] command [args...]
  -f  also trace forked children (until they exec)
  -e  only trace these syscalls
  -o  write the trace to a file instead of stderr";

const SVC: u32 = 0xd400_1001; // svc #0x80
const BRK: u32 = 0xd420_0000; // brk #0
const RET_X17: u32 = 0xd65f_0220; // ret x17

/// Where the trampoline lives in traced processes: an address nothing else uses.
/// We use registers that syscall stubs leave free: x17 says where to go back to, and x14 and x15
/// keep the first two arguments, which the result overwrites, in case the call must be restarted.
const TRAMPOLINE: u64 = 0x2000_0000_0000;
const TRAMPOLINE_CODE: [u32; 4] = [SVC, BRK, SVC, RET_X17];
const TRACED_CALL: u64 = TRAMPOLINE;
const TRACED_RETURN: u64 = TRAMPOLINE + 4;
const MACH_TRAP: u64 = TRAMPOLINE + 8;

/// The call dyld makes to map the shared libraries.
const SHARED_REGION_CHECK: u64 = 294;

const CARRY: u32 = 1 << 29; // set in cpsr when a syscall fails

struct Options {
    follow_forks: bool,
    only: Option<HashSet<String>>,
    output: Box<dyn Write>,
    command: Vec<CString>,
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options {
        follow_forks: false,
        only: None,
        output: Box::new(io::stderr()),
        command: vec![],
    };
    let mut args = std::env::args().skip(1).peekable();
    while let Some(flag) = args.next_if(|arg| arg.starts_with('-')) {
        let mut value = || args.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "-f" => options.follow_forks = true,
            "-e" => {
                let names = value()?;
                let names = names.trim_start_matches("trace=").split(',');
                let names: HashSet<_> = names.map(String::from).collect();
                let table = syscalls::table();
                if let Some(name) = names
                    .iter()
                    .find(|name| !table.values().any(|call| call.name == **name))
                {
                    return Err(format!("macstrace: unknown syscall {name}"));
                }
                options.only = Some(names);
            }
            "-o" => {
                let path = value()?;
                options.output =
                    Box::new(File::create(&path).map_err(|error| format!("{path}: {error}"))?);
            }
            _ => return Err(USAGE.into()),
        }
    }
    options.command = args.map(|arg| CString::new(arg).unwrap()).collect();
    if options.command.is_empty() {
        Err(USAGE.into())
    } else {
        Ok(options)
    }
}

/// A syscall that has been entered but has not returned.
struct Pending {
    pid: i32,
    number: u64,
    args: [u64; 8],
    text: String,
}

struct Tracer {
    options: Options,
    syscalls: HashMap<u64, Syscall>,
    breakpoints: HashSet<u64>,
    root: i32,
    /// A stack per thread, as a signal handler can make calls while another is interrupted.
    pending: HashMap<Thread, Vec<Pending>>,
    /// Threads sent a signal that has no handler, so should not notice it.
    undisturbed: HashSet<Thread>,
    /// Whether the process is yet to be continued after we attached to it.
    starting: bool,
}

impl Tracer {
    fn new(options: Options, root: i32) -> Self {
        Tracer {
            options,
            syscalls: syscalls::table(),
            breakpoints: HashSet::new(),
            root,
            pending: HashMap::new(),
            undisturbed: HashSet::new(),
            starting: true,
        }
    }

    /// Prepares a process that is about to run its first instruction on `thread`.
    fn install(&mut self, task: Task, thread: Thread) -> io::Result<()> {
        task.allocate_at(TRAMPOLINE)?;
        task.write_code(TRAMPOLINE, &TRAMPOLINE_CODE)?;
        self.patch(task, task.region(thread.state()?.__pc)?)
    }

    fn patch(&mut self, task: Task, range: Range<u64>) -> io::Result<()> {
        let code = task.read(range.start, (range.end - range.start) as usize);
        let code = code.ok_or(io::Error::other("cannot read code"))?;
        let mut code: Vec<_> = code
            .as_chunks()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect();
        // Already patched, and other threads may be running it.
        if !code.contains(&SVC) {
            return Ok(());
        }
        for (i, instruction) in code
            .iter_mut()
            .enumerate()
            .filter(|(_, instruction)| **instruction == SVC)
        {
            *instruction = BRK;
            self.breakpoints.insert(range.start + i as u64 * 4);
        }
        task.write_code(range.start, &code)
    }

    fn print(&mut self, pid: i32, line: &str) -> io::Result<()> {
        if pid != self.root {
            write!(self.options.output, "[pid {pid}] ")?;
        }
        writeln!(self.options.output, "{line}")
    }

    fn run(&mut self, port: &ExceptionPort) -> io::Result<()> {
        while let Some(exception) = port.next()? {
            let handled = match exception.kind {
                EXC_BREAKPOINT => self.breakpoint(&exception)?,
                EXC_SOFTWARE if exception.code[0] == EXC_SOFT_SIGNAL as u64 => {
                    self.signal(&exception)?
                }
                _ => false,
            };
            exception.reply(handled)?;
        }
        let unfinished: Vec<_> = self.pending.drain().flat_map(|(_, calls)| calls).collect();
        unfinished
            .iter()
            .try_for_each(|call| self.print(call.pid, &format!("{} <unfinished ...>", call.text)))
    }

    /// Returns whether the breakpoint was one of ours.
    fn breakpoint(&mut self, exception: &Exception) -> io::Result<bool> {
        // A thread can be killed while stopped here, in which case there is nothing left to do.
        let Ok(mut state) = exception.thread.state() else {
            return Ok(true);
        };
        if state.__pc == TRACED_RETURN {
            let value = state.__x[0];
            let failed = state.__cpsr & CARRY != 0;
            let interrupted = failed && value == libc::EINTR as u64;
            if self.undisturbed.remove(&exception.thread) && interrupted {
                // Only being ptraced makes such a signal interrupt a call.
                state.__x[0] = state.__x[14];
                state.__x[1] = state.__x[15];
                state.__pc = TRACED_CALL;
            } else {
                self.syscall_returned(exception, value, failed)?;
                if state.__x[16] == SHARED_REGION_CHECK && !failed {
                    stub_code()
                        .into_iter()
                        .try_for_each(|range| self.patch(exception.task, range))?;
                }
                state.__pc = state.__x[17];
            }
        } else if self.breakpoints.contains(&state.__pc) {
            state.__x[17] = state.__pc + 4;
            state.__x[14] = state.__x[0];
            state.__x[15] = state.__x[1];
            // Mach traps have negative numbers.
            if (state.__x[16] as i32) < 0 {
                state.__pc = MACH_TRAP;
            } else {
                self.syscall_entered(exception, state.__x[16], state.__x[..8].try_into().unwrap())?;
                state.__pc = TRACED_CALL;
            }
        } else {
            return Ok(false);
        }
        let _ = exception.thread.set_state(&state);
        Ok(true)
    }

    fn syscall_entered(
        &mut self,
        exception: &Exception,
        number: u64,
        args: [u64; 8],
    ) -> io::Result<()> {
        let Some(call) = self.syscalls.get(&number) else {
            return Ok(());
        };
        let pid = exception.task.pid();
        let wanted = self
            .options
            .only
            .as_ref()
            .is_none_or(|only| only.contains(call.name));
        if !wanted || (pid != self.root && !self.options.follow_forks) {
            return Ok(());
        }
        let text = call.format(exception.task, &args, None);
        if call.never_returns() {
            return self.print(pid, &format!("{text} = ?"));
        }
        self.pending
            .entry(exception.thread)
            .or_default()
            .push(Pending {
                pid,
                number,
                args,
                text,
            });
        Ok(())
    }

    fn syscall_returned(
        &mut self,
        exception: &Exception,
        value: u64,
        failed: bool,
    ) -> io::Result<()> {
        // There is nothing pending for filtered calls, or in the child side of a fork.
        let Some(call) = self.pending.get_mut(&exception.thread).and_then(Vec::pop) else {
            return Ok(());
        };
        let syscall = &self.syscalls[&call.number];
        let text = match failed {
            false if syscall.has_outputs() => {
                syscall.format(exception.task, &call.args, Some(value))
            }
            _ => call.text,
        };
        let result = if failed {
            format_error(value as i32)
        } else {
            format_result(value)
        };
        self.print(call.pid, &format!("{text} = {result}"))
    }

    /// Being ptraced, the root process reports signals, and each exec as a SIGTRAP.
    fn signal(&mut self, exception: &Exception) -> io::Result<bool> {
        let mut signal = exception.code[1] as i32;
        match signal {
            // After an exec, unlike any other trap, our trampoline is gone.
            libc::SIGTRAP if exception.task.read(TRAMPOLINE, 4).is_none() => {
                let root = self.root;
                let calls = self
                    .pending
                    .extract_if(|_, calls| calls.iter().any(|call| call.pid == root));
                let calls: Vec<_> = calls.flat_map(|(_, calls)| calls).collect();
                for call in calls.iter().filter(|call| call.text.starts_with("execve(")) {
                    self.print(root, &format!("{} = 0", call.text))?;
                }
                self.install(exception.task, exception.thread)?;
                signal = 0;
            }
            // Attaching stops the process, then we continue it.
            libc::SIGSTOP | libc::SIGCONT if self.starting => {
                self.starting = signal == libc::SIGSTOP;
                signal = 0;
            }
            _ => {
                self.print(self.root, &format!("--- {} ---", format_signal(signal)))?;
                if has_handler(self.root, signal) {
                    self.undisturbed.remove(&exception.thread);
                } else {
                    self.undisturbed.insert(exception.thread);
                }
            }
        }
        const PT_THUPDATE: i32 = 13;
        unsafe {
            libc::ptrace(
                PT_THUPDATE,
                self.root,
                exception.thread.0 as usize as *mut _,
                signal,
            )
        };
        Ok(true)
    }
}

fn has_handler(pid: i32, signal: i32) -> bool {
    // The size of struct kinfo_proc, and its kp_proc.p_sigcatch field, in <sys/sysctl.h>.
    const SIZE: usize = 648;
    const CAUGHT: usize = 236;
    let mut info = [0u8; SIZE];
    let mut len = SIZE;
    let mut name = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            4,
            info.as_mut_ptr().cast(),
            &mut len,
            null_mut(),
            0,
        )
    };
    let caught = u32::from_ne_bytes(info[CAUGHT..CAUGHT + 4].try_into().unwrap());
    caught & (1 << (signal - 1)) != 0
}

fn spawn_suspended(command: &[CString]) -> io::Result<i32> {
    unsafe extern "C" {
        static environ: *const *mut libc::c_char;
    }
    let mut argv: Vec<_> = command.iter().map(|arg| arg.as_ptr().cast_mut()).collect();
    argv.push(null_mut());
    let mut pid = 0;
    let error = unsafe {
        let mut attributes = null_mut();
        libc::posix_spawnattr_init(&mut attributes);
        libc::posix_spawnattr_setflags(&mut attributes, libc::POSIX_SPAWN_START_SUSPENDED as i16);
        libc::posix_spawnp(
            &mut pid,
            argv[0],
            std::ptr::null(),
            &attributes,
            argv.as_ptr(),
            environ,
        )
    };
    if error == 0 {
        Ok(pid)
    } else {
        Err(io::Error::from_raw_os_error(error))
    }
}

fn attach(pid: i32) -> io::Result<(Task, ExceptionPort)> {
    let task = Task::for_pid(pid).map_err(|error| {
        io::Error::other(format!(
            "{error}\nmacOS refused control of the process. Check that macstrace is signed with \
             debugger.entitlements,\nthat you approved the request to control another process, and that the target is \
             neither\nan Apple binary nor a hardened app, which SIP protects."
        ))
    })?;
    let port = ExceptionPort::new(task)?;
    // Besides reporting signals and execs, this lets the target run modified code.
    if unsafe { libc::ptrace(libc::PT_ATTACHEXC, pid, null_mut(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((task, port))
}

fn trace(options: Options) -> io::Result<i32> {
    let program = options.command[0].to_string_lossy().into_owned();
    let pid = spawn_suspended(&options.command)
        .map_err(|error| io::Error::other(format!("{program}: {error}")))?;
    let mut tracer = Tracer::new(options, pid);
    let traced = attach(pid).and_then(|(task, port)| {
        tracer.install(task, task.first_thread()?)?;
        unsafe {
            // Ctrl-C is for the target; we finish when it does.
            libc::signal(libc::SIGINT, libc::SIG_IGN);
            libc::signal(libc::SIGQUIT, libc::SIG_IGN);
            libc::kill(pid, libc::SIGCONT);
        }
        tracer.run(&port)
    });
    if let Err(error) = traced {
        // Don't wait for it: its threads may be stopped until we exit and release them.
        unsafe { libc::kill(pid, libc::SIGKILL) };
        return Err(error);
    }
    let mut status = 0;
    unsafe { libc::waitpid(pid, &mut status, 0) };
    if libc::WIFSIGNALED(status) {
        let signal = libc::WTERMSIG(status);
        tracer.print(pid, &format!("+++ killed by {} +++", format_signal(signal)))?;
        return Ok(128 + signal);
    }
    let code = libc::WEXITSTATUS(status);
    tracer.print(pid, &format!("+++ exited with {code} +++"))?;
    Ok(code)
}

fn main() {
    let result = parse_args()
        .and_then(|options| trace(options).map_err(|error| format!("macstrace: {error}")));
    std::process::exit(result.unwrap_or_else(|message| {
        eprintln!("{message}");
        1
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_syscall_stubs_in_both_libraries() {
        let stubs = stub_code().into_iter().map(|range| {
            let words = Task::current()
                .read(range.start, (range.end - range.start) as usize)
                .unwrap();
            words
                .as_chunks()
                .0
                .iter()
                .filter(|word| **word == SVC.to_le_bytes())
                .count()
        });
        assert!(stubs.into_iter().all(|count| count > 100));
    }
}
