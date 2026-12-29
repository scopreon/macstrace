//! The syscall table, and strace-style formatting of arguments and results.

use crate::mach::Task;
use std::{collections::HashMap, ffi::CStr, mem::size_of};

/// One `number name argument-kinds...` line per syscall; `?` means the signature is unknown.
const TABLE: &str = include_str!("syscalls.txt");
const MAX_DATA: usize = 32;
const MAX_PATH: usize = 1024;
const MAX_ARGV: u64 = 32;

pub struct Syscall {
    pub name: &'static str,
    kinds: Vec<&'static str>,
}

pub fn table() -> HashMap<u64, Syscall> {
    TABLE
        .lines()
        .map(|line| {
            let mut words = line.split(' ');
            let number = words.next().unwrap().parse().unwrap();
            let name = words.next().unwrap();
            (
                number,
                Syscall {
                    name,
                    kinds: words.collect(),
                },
            )
        })
        .collect()
}

impl Syscall {
    pub fn never_returns(&self) -> bool {
        matches!(self.name, "exit" | "sigreturn" | "bsdthread_terminate")
    }

    /// Whether some arguments are only meaningful once the kernel has filled them in.
    pub fn has_outputs(&self) -> bool {
        self.kinds
            .iter()
            .any(|kind| matches!(*kind, "rbuf" | "rbytes" | "stat"))
    }

    /// Formats the call. `ret` is the return value if the call has succeeded, else `None`.
    pub fn format(&self, task: Task, args: &[u64; 8], ret: Option<u64>) -> String {
        if self.kinds == ["?"] {
            return format!(
                "{}({:#x}, {:#x}, {:#x}, {:#x}, ...)",
                self.name, args[0], args[1], args[2], args[3]
            );
        }
        let mut shown = Vec::new();
        for (i, &kind) in self.kinds.iter().enumerate() {
            let arg = args[i];
            shown.push(match kind {
                "mode"
                    if i > 0
                        && self.kinds[i - 1] == "oflags"
                        && args[i - 1] as i32 & libc::O_CREAT == 0 =>
                {
                    break;
                }
                "buf" => data(task, arg, args[i + 1]),
                "rbuf" => ret.map_or_else(|| pointer(arg), |len| data(task, arg, len)),
                "rbytes" => ret.map_or_else(|| pointer(arg), |_| data(task, arg, args[i + 1])),
                "stat" => ret.map_or_else(|| pointer(arg), |_| stat(task, arg)),
                "sockaddr" => sockaddr(task, arg, args[i + 1]),
                _ => scalar(task, kind, arg),
            });
        }
        format!("{}({})", self.name, shown.join(", "))
    }
}

fn scalar(task: Task, kind: &str, arg: u64) -> String {
    match kind {
        "fd" => (arg as i32).to_string(),
        "atfd" if arg as i32 == libc::AT_FDCWD => "AT_FDCWD".into(),
        "atfd" => (arg as i32).to_string(),
        // A negative 32-bit int usually has zeros in the upper half of its register.
        "int" if arg >> 32 == 0 => (arg as i32).to_string(),
        "int" => (arg as i64).to_string(),
        "offset" => (arg as i64).to_string(),
        "size" => arg.to_string(),
        "hex" => format!("{arg:#x}"),
        "ptr" => pointer(arg),
        "mode" => format!("0{:o}", arg as u16),
        "str" => string(task, arg),
        "strv" => string_array(task, arg),
        "oflags" => open_flags(arg as i32),
        "prot" => flags(arg as i32, "PROT_NONE", PROT),
        "mapflags" => flags(arg as i32, "MAP_FILE", MAP),
        "fcntl" => name_of(arg as i32, FCNTL),
        _ => unreachable!("unknown argument kind {kind}"),
    }
}

pub fn format_error(errno: i32) -> String {
    let text = unsafe { CStr::from_ptr(libc::strerror(errno)) }.to_string_lossy();
    format!("-1 {} ({text})", name_of(errno, ERRNO))
}

pub fn format_signal(signal: i32) -> String {
    name_of(signal, SIGNAL)
}

pub fn format_result(value: u64) -> String {
    match value {
        0..0x1_0000_0000 => value.to_string(),
        u64::MAX => "-1".into(),
        _ => format!("{value:#x}"),
    }
}

fn pointer(address: u64) -> String {
    if address == 0 {
        "NULL".into()
    } else {
        format!("{address:#x}")
    }
}

fn quote(bytes: &[u8], truncated: bool) -> String {
    format!(
        "\"{}\"{}",
        bytes.escape_ascii(),
        if truncated { "..." } else { "" }
    )
}

fn data(task: Task, address: u64, len: u64) -> String {
    let shown = len.min(MAX_DATA as u64) as usize;
    match task.read(address, shown) {
        Some(bytes) => quote(&bytes, len > shown as u64),
        None => pointer(address),
    }
}

fn string(task: Task, address: u64) -> String {
    match task.read_string(address, MAX_PATH) {
        Some(bytes) => quote(&bytes, bytes.len() == MAX_PATH),
        None => pointer(address),
    }
}

fn string_array(task: Task, address: u64) -> String {
    let mut items = Vec::new();
    for i in 0..MAX_ARGV {
        match task.read_value::<u64>(address + i * 8) {
            Some(0) => return format!("[{}]", items.join(", ")),
            Some(item) => items.push(string(task, item)),
            None => return pointer(address),
        }
    }
    format!("[{}, ...]", items.join(", "))
}

fn stat(task: Task, address: u64) -> String {
    let Some(stat) = task.read_value::<libc::stat>(address) else {
        return pointer(address);
    };
    let kind = name_of((stat.st_mode & libc::S_IFMT) as i32, FILE_TYPE);
    format!(
        "{{st_mode={kind}|0{:o}, st_size={}, ...}}",
        stat.st_mode & 0o7777,
        stat.st_size
    )
}

fn sockaddr(task: Task, address: u64, len: u64) -> String {
    let Some(raw) = task.read(address, len.min(128) as usize) else {
        return pointer(address);
    };
    let port = |raw: &[u8]| u16::from_be_bytes([raw[2], raw[3]]);
    match raw.get(1).map(|&family| family as i32) {
        Some(libc::AF_INET) if raw.len() >= size_of::<libc::sockaddr_in>() => {
            let ip = std::net::Ipv4Addr::from(<[u8; 4]>::try_from(&raw[4..8]).unwrap());
            format!("{{AF_INET, {ip}:{}}}", port(&raw))
        }
        Some(libc::AF_INET6) if raw.len() >= size_of::<libc::sockaddr_in6>() => {
            let ip = std::net::Ipv6Addr::from(<[u8; 16]>::try_from(&raw[8..24]).unwrap());
            format!("{{AF_INET6, [{ip}]:{}}}", port(&raw))
        }
        Some(libc::AF_UNIX) => {
            let path = raw[2..].split(|&byte| byte == 0).next().unwrap();
            format!("{{AF_UNIX, {}}}", quote(path, false))
        }
        _ => pointer(address),
    }
}

type Names = &'static [(i32, &'static str)];

fn name_of(value: i32, names: Names) -> String {
    let found = names.iter().find(|(candidate, _)| *candidate == value);
    found.map_or_else(|| value.to_string(), |(_, name)| name.to_string())
}

fn flags(value: i32, zero: &str, names: Names) -> String {
    let mut rest = value;
    let mut set = Vec::new();
    for &(bit, name) in names {
        if value & bit != 0 {
            rest &= !bit;
            set.push(name.to_string());
        }
    }
    if rest != 0 {
        set.push(format!("{rest:#x}"));
    }
    if set.is_empty() {
        zero.into()
    } else {
        set.join("|")
    }
}

fn open_flags(value: i32) -> String {
    let access = name_of(value & libc::O_ACCMODE, OPEN_ACCESS);
    match value & !libc::O_ACCMODE {
        0 => access,
        rest => format!("{access}|{}", flags(rest, "", OPEN)),
    }
}

macro_rules! names {
    ($($name:ident)*) => { &[$((libc::$name as i32, stringify!($name))),*] };
}

const OPEN_ACCESS: Names = names!(O_RDONLY O_WRONLY O_RDWR);
const OPEN: Names = names!(O_NONBLOCK O_APPEND O_CREAT O_TRUNC O_EXCL O_NOFOLLOW O_CLOEXEC O_DIRECTORY O_NOCTTY O_SYNC);
const PROT: Names = names!(PROT_READ PROT_WRITE PROT_EXEC);
const MAP: Names = names!(MAP_SHARED MAP_PRIVATE MAP_FIXED MAP_ANON MAP_JIT MAP_NORESERVE);
const FILE_TYPE: Names = names!(S_IFREG S_IFDIR S_IFCHR S_IFBLK S_IFIFO S_IFLNK S_IFSOCK);
const FCNTL: Names = names!(
    F_DUPFD F_GETFD F_SETFD F_GETFL F_SETFL F_GETLK F_SETLK F_SETLKW F_DUPFD_CLOEXEC
    F_GETPATH F_FULLFSYNC F_NOCACHE F_RDADVISE F_PREALLOCATE
);
const SIGNAL: Names = names!(
    SIGHUP SIGINT SIGQUIT SIGILL SIGTRAP SIGABRT SIGEMT SIGFPE SIGKILL SIGBUS SIGSEGV SIGSYS
    SIGPIPE SIGALRM SIGTERM SIGURG SIGSTOP SIGTSTP SIGCONT SIGCHLD SIGTTIN SIGTTOU SIGIO SIGXCPU
    SIGXFSZ SIGVTALRM SIGPROF SIGWINCH SIGINFO SIGUSR1 SIGUSR2
);
const ERRNO: Names = names!(
    EPERM ENOENT ESRCH EINTR EIO ENXIO E2BIG ENOEXEC EBADF ECHILD EDEADLK ENOMEM EACCES EFAULT
    ENOTBLK EBUSY EEXIST EXDEV ENODEV ENOTDIR EISDIR EINVAL ENFILE EMFILE ENOTTY ETXTBSY EFBIG
    ENOSPC ESPIPE EROFS EMLINK EPIPE EDOM ERANGE EAGAIN EINPROGRESS EALREADY ENOTSOCK
    EDESTADDRREQ EMSGSIZE EPROTOTYPE ENOPROTOOPT EPROTONOSUPPORT ESOCKTNOSUPPORT ENOTSUP
    EPFNOSUPPORT EAFNOSUPPORT EADDRINUSE EADDRNOTAVAIL ENETDOWN ENETUNREACH ENETRESET
    ECONNABORTED ECONNRESET ENOBUFS EISCONN ENOTCONN ESHUTDOWN ETOOMANYREFS ETIMEDOUT
    ECONNREFUSED ELOOP ENAMETOOLONG EHOSTDOWN EHOSTUNREACH ENOTEMPTY EPROCLIM EUSERS EDQUOT
    ESTALE EREMOTE EBADRPC ERPCMISMATCH EPROGUNAVAIL EPROGMISMATCH EPROCUNAVAIL ENOLCK ENOSYS
    EFTYPE EAUTH ENEEDAUTH EPWROFF EDEVERR EOVERFLOW EBADEXEC EBADARCH ESHLIBVERS EBADMACHO
    ECANCELED EIDRM ENOMSG EILSEQ ENOATTR EBADMSG EMULTIHOP ENODATA ENOLINK ENOSR ENOSTR EPROTO
    ETIME EOPNOTSUPP ENOPOLICY ENOTRECOVERABLE EOWNERDEAD EQFULL
);

#[cfg(test)]
mod tests {
    use super::*;

    fn format(name: &str, args: &[u64], ret: Option<u64>) -> String {
        let table = table();
        let call = table.values().find(|call| call.name == name).unwrap();
        let mut all = [0; 8];
        all[..args.len()].copy_from_slice(args);
        call.format(Task::current(), &all, ret)
    }

    #[test]
    fn every_signature_formats() {
        for call in table().values() {
            for ret in [None, Some(0)] {
                assert!(
                    call.format(Task::current(), &[0; 8], ret)
                        .starts_with(call.name)
                );
            }
        }
    }

    #[test]
    fn decodes_paths_and_flags() {
        let path = c"/tmp/a\n".as_ptr() as u64;
        let create = (libc::O_WRONLY | libc::O_CREAT) as u64;
        assert_eq!(
            format("open", &[path, create, 0o644], None),
            r#"open("/tmp/a\n", O_WRONLY|O_CREAT, 0644)"#
        );
        assert_eq!(
            format("open", &[path, 0, 0o644], None),
            r#"open("/tmp/a\n", O_RDONLY)"#
        );
        assert_eq!(format("open", &[0, 0], None), "open(NULL, O_RDONLY)");
    }

    #[test]
    fn output_buffers_use_the_returned_length() {
        let buffer = b"hello world".as_ptr() as u64;
        assert_eq!(
            format("read", &[3, buffer, 4096], Some(5)),
            r#"read(3, "hello", 4096)"#
        );
        assert_eq!(format("read", &[3, 0, 4096], None), "read(3, NULL, 4096)");
    }

    #[test]
    fn truncates_long_buffers() {
        let buffer = [b'x'; 40];
        let expected = format!("write(1, \"{}\"..., 40)", "x".repeat(MAX_DATA));
        assert_eq!(
            format("write", &[1, buffer.as_ptr() as u64, 40], None),
            expected
        );
    }

    #[test]
    fn formats_results() {
        assert_eq!(
            format_error(libc::ENOENT),
            "-1 ENOENT (No such file or directory)"
        );
        assert_eq!(format_result(u64::MAX), "-1");
        assert_eq!(format_result(3_000_000_000), "3000000000");
        assert_eq!(format_result(0x1_0000_4000), "0x100004000");
    }
}
