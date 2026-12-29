//! Thin safe-ish wrappers over the Mach calls needed to control another process.

use mach2::{
    exception_types::*, kern_return::*, mach_port::*, message::*, port::*,
    structs::arm_thread_state64_t, thread_act::*, thread_status::ARM_THREAD_STATE64, traps::*,
    vm::*, vm_prot::*,
};
use std::{
    io,
    mem::{size_of, zeroed},
    ops::Range,
    ptr::null_mut,
};

const NOTIFY_NO_SENDERS: i32 = mach2::notify::MACH_NOTIFY_NO_SENDERS;
const PAGE: u64 = 0x4000;

unsafe extern "C" {
    fn pid_for_task(task: mach_port_t, pid: *mut i32) -> kern_return_t;
    fn mach_error_string(error: kern_return_t) -> *const libc::c_char;
}

fn check(what: &str, result: kern_return_t) -> io::Result<()> {
    if result == KERN_SUCCESS {
        return Ok(());
    }
    let text = unsafe { std::ffi::CStr::from_ptr(mach_error_string(result)) }.to_string_lossy();
    Err(io::Error::other(format!("{what}: {text}")))
}

#[derive(Clone, Copy)]
pub struct Task(mach_port_t);

impl Task {
    #[cfg(test)]
    pub fn current() -> Self {
        Task(unsafe { mach_task_self() })
    }

    pub fn for_pid(pid: i32) -> io::Result<Self> {
        let mut task = 0;
        check("task_for_pid", unsafe {
            task_for_pid(mach_task_self(), pid, &mut task)
        })?;
        Ok(Task(task))
    }

    pub fn pid(self) -> i32 {
        let mut pid = -1;
        unsafe { pid_for_task(self.0, &mut pid) };
        pid
    }

    pub fn read(self, address: u64, len: usize) -> Option<Vec<u8>> {
        if address == 0 {
            return None;
        }
        let mut bytes = vec![0; len];
        let mut read = 0;
        let result = unsafe {
            mach_vm_read_overwrite(
                self.0,
                address,
                len as u64,
                bytes.as_mut_ptr() as u64,
                &mut read,
            )
        };
        (result == KERN_SUCCESS).then_some(bytes)
    }

    /// `T` must be plain old data.
    pub fn read_value<T>(self, address: u64) -> Option<T> {
        let bytes = self.read(address, size_of::<T>())?;
        Some(unsafe { bytes.as_ptr().cast::<T>().read_unaligned() })
    }

    /// Reads a NUL-terminated string, stopping at `max` bytes.
    pub fn read_string(self, address: u64, max: usize) -> Option<Vec<u8>> {
        let mut string = Vec::new();
        while string.len() < max {
            // Never read past the page the string is known to reach.
            let at = address + string.len() as u64;
            let len = (max - string.len()).min((PAGE - at % PAGE) as usize);
            let chunk = self.read(at, len)?;
            if let Some(end) = chunk.iter().position(|&byte| byte == 0) {
                string.extend(&chunk[..end]);
                break;
            }
            string.extend(chunk);
        }
        Some(string)
    }

    /// Overwrites code, giving this task its own copy of any shared pages.
    pub fn write_code(self, address: u64, code: &[u32]) -> io::Result<()> {
        let len = size_of_val(code);
        let start = address & !(PAGE - 1);
        let size = (address + len as u64).next_multiple_of(PAGE) - start;
        unsafe {
            let writable = VM_PROT_READ | VM_PROT_WRITE | VM_PROT_COPY;
            check(
                "make code writable",
                mach_vm_protect(self.0, start, size, 0, writable),
            )?;
            check(
                "write code",
                mach_vm_write(self.0, address, code.as_ptr() as usize, len as u32),
            )?;
            check(
                "make code executable",
                mach_vm_protect(self.0, start, size, 0, VM_PROT_READ | VM_PROT_EXECUTE),
            )
        }
    }

    /// The bounds of the mapping containing `address`.
    pub fn region(self, mut address: u64) -> io::Result<Range<u64>> {
        use mach2::vm_region::{VM_REGION_BASIC_INFO_64, vm_region_basic_info_64};
        let (mut size, mut object) = (0, 0);
        let mut count = vm_region_basic_info_64::count();
        let result = unsafe {
            let mut info: vm_region_basic_info_64 = zeroed();
            let info = (&raw mut info).cast();
            mach_vm_region(
                self.0,
                &mut address,
                &mut size,
                VM_REGION_BASIC_INFO_64,
                info,
                &mut count,
                &mut object,
            )
        };
        check("find mapping", result).map(|()| address..address + size)
    }

    /// The thread of a process that has only just started.
    pub fn first_thread(self) -> io::Result<Thread> {
        let (mut threads, mut count) = (null_mut(), 0);
        check("task_threads", unsafe {
            mach2::task::task_threads(self.0, &mut threads, &mut count)
        })?;
        Ok(Thread(unsafe { *threads }))
    }

    pub fn allocate_at(self, mut address: u64) -> io::Result<()> {
        const VM_FLAGS_FIXED: i32 = 0;
        check("allocate", unsafe {
            mach_vm_allocate(self.0, &mut address, PAGE, VM_FLAGS_FIXED)
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Thread(pub mach_port_t);

impl Thread {
    pub fn state(self) -> io::Result<arm_thread_state64_t> {
        unsafe {
            let mut state: arm_thread_state64_t = zeroed();
            let mut count = arm_thread_state64_t::count();
            let result = thread_get_state(
                self.0,
                ARM_THREAD_STATE64,
                (&raw mut state).cast(),
                &mut count,
            );
            check("thread_get_state", result).map(|()| state)
        }
    }

    pub fn set_state(self, state: &arm_thread_state64_t) -> io::Result<()> {
        let state = (state as *const arm_thread_state64_t).cast_mut().cast();
        let count = arm_thread_state64_t::count();
        check("thread_set_state", unsafe {
            thread_set_state(self.0, ARM_THREAD_STATE64, state, count)
        })
    }
}

/// `mach_exception_raise` request, as laid out by MIG.
#[repr(C, packed(4))]
#[derive(Clone, Copy)]
struct Request {
    header: mach_msg_header_t,
    body: mach_msg_body_t,
    thread: mach_msg_port_descriptor_t,
    task: mach_msg_port_descriptor_t,
    ndr: [u8; 8],
    exception: u32,
    code_count: u32,
    code: [u64; 2],
    trailer: [u8; 128],
}

#[repr(C)]
struct Reply {
    header: mach_msg_header_t,
    ndr: [u8; 8],
    result: kern_return_t,
}

pub struct Exception {
    pub task: Task,
    pub thread: Thread,
    pub kind: u32,
    pub code: [u64; 2],
    header: mach_msg_header_t,
    ndr: [u8; 8],
}

impl Exception {
    /// Resumes the thread, or if not `handled` lets the exception take its normal course.
    pub fn reply(self, handled: bool) -> io::Result<()> {
        let mut reply = Reply {
            header: self.header,
            ndr: self.ndr,
            result: if handled { KERN_SUCCESS } else { KERN_FAILURE },
        };
        let size = size_of::<Reply>() as u32;
        reply.header.msgh_bits = MACH_MSGH_BITS(MACH_MSG_TYPE_MOVE_SEND_ONCE, 0);
        reply.header.msgh_local_port = MACH_PORT_NULL;
        reply.header.msgh_id += 100;
        let result = unsafe {
            mach_msg(
                &mut reply.header,
                MACH_SEND_MSG,
                size,
                0,
                MACH_PORT_NULL,
                MACH_MSG_TIMEOUT_NONE,
                MACH_PORT_NULL,
            )
        };
        // The thread may have been killed while we were looking at it.
        if result == MACH_SEND_INVALID_DEST {
            Ok(())
        } else {
            check("reply to exception", result)
        }
    }
}

/// Receives the exceptions of a task and, since they inherit it, all tasks it forks.
pub struct ExceptionPort(mach_port_t);

impl ExceptionPort {
    pub fn new(task: Task) -> io::Result<Self> {
        let mut port = 0;
        let mut previous = 0;
        unsafe {
            let own = mach_task_self();
            check(
                "allocate port",
                mach_port_allocate(own, MACH_PORT_RIGHT_RECEIVE, &mut port),
            )?;
            check(
                "insert send right",
                mach_port_insert_right(own, port, port, MACH_MSG_TYPE_MAKE_SEND),
            )?;
            let mask = EXC_MASK_BREAKPOINT | EXC_MASK_SOFTWARE;
            let behavior = (EXCEPTION_DEFAULT | MACH_EXCEPTION_CODES) as i32;
            let result = mach2::task::task_set_exception_ports(
                task.0,
                mask,
                port,
                behavior,
                ARM_THREAD_STATE64,
            );
            check("task_set_exception_ports", result)?;
            // With our own send right gone, "no senders" means every traced task has gone too.
            check("drop send right", mach_port_deallocate(own, port))?;
            let result = mach_port_request_notification(
                own,
                port,
                NOTIFY_NO_SENDERS,
                0,
                port,
                MACH_MSG_TYPE_MAKE_SEND_ONCE,
                &mut previous,
            );
            check("request notification", result)?;
        }
        Ok(ExceptionPort(port))
    }

    /// Waits for the next exception; `None` once no traced tasks remain.
    ///
    /// The port rights received are deliberately kept, so a thread's port name stays unique.
    pub fn next(&self) -> io::Result<Option<Exception>> {
        let mut request: Request = unsafe { zeroed() };
        let size = size_of::<Request>() as u32;
        let header = (&raw mut request).cast();
        let result = unsafe {
            mach_msg(
                header,
                MACH_RCV_MSG,
                0,
                size,
                self.0,
                MACH_MSG_TIMEOUT_NONE,
                MACH_PORT_NULL,
            )
        };
        check("receive exception", result)?;
        if request.header.msgh_id == NOTIFY_NO_SENDERS {
            return Ok(None);
        }
        Ok(Some(Exception {
            task: Task(request.task.name),
            thread: Thread(request.thread.name),
            kind: request.exception,
            code: request.code,
            header: request.header,
            ndr: request.ndr,
        }))
    }
}

/// The `__text` sections holding syscall stubs, as mapped in this process. They come from the
/// shared cache, so they are at the same address in every process until reboot.
pub fn stub_code() -> Vec<Range<u64>> {
    use mach2::{loader::mach_header_64, task::task_info, task_info::*};
    unsafe extern "C" {
        fn getsectiondata(
            header: *const mach_header_64,
            segment: *const libc::c_char,
            section: *const libc::c_char,
            size: *mut usize,
        ) -> *const u8;
    }
    unsafe {
        let mut libsystem_kernel: libc::Dl_info = zeroed();
        libc::dladdr(libc::getpid as *const libc::c_void, &mut libsystem_kernel);

        let mut info: task_dyld_info = zeroed();
        let mut count = (size_of::<task_dyld_info>() / 4) as u32;
        task_info(
            mach_task_self(),
            TASK_DYLD_INFO,
            (&raw mut info).cast(),
            &mut count,
        );
        // The dyldImageLoadAddress field of struct dyld_all_image_infos, in <mach-o/dyld_images.h>.
        let dyld = *((info.all_image_info_addr + 32) as *const *const mach_header_64);

        [libsystem_kernel.dli_fbase as *const mach_header_64, dyld]
            .map(|header| {
                let mut size = 0;
                let start =
                    getsectiondata(header, c"__TEXT".as_ptr(), c"__text".as_ptr(), &mut size)
                        as u64;
                start..start + size as u64
            })
            .into()
    }
}
