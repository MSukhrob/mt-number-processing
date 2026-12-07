//! Small questions we ask the operating system directly.
//!
//! Rust's `std::thread::ThreadId` is just a counter inside our program. The
//! numbers below are the ones the *kernel* uses, so they match what you see in
//! Task Manager / Process Explorer on Windows or `ps -T` / `top -H` on Linux.

/// Process id. Every worker thread reports the same value.
pub fn process_id() -> u32 {
    std::process::id()
}

/// Kernel thread id of the calling thread. Different for every worker.
pub fn thread_id() -> u64 {
    #[cfg(windows)]
    {
        // SAFETY: plain Win32 call with no arguments.
        unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() as u64 }
    }
    #[cfg(target_os = "linux")]
    {
        // SAFETY: gettid has no arguments and cannot fail.
        unsafe { libc::syscall(libc::SYS_gettid) as u64 }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        0
    }
}

/// The logical CPU the calling thread is running on *right now*.
/// The scheduler may move the thread to another CPU a moment later.
pub fn current_cpu() -> Option<u32> {
    #[cfg(windows)]
    {
        // SAFETY: plain Win32 call with no arguments.
        Some(unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessorNumber() })
    }
    #[cfg(target_os = "linux")]
    {
        // SAFETY: sched_getcpu has no arguments; it returns -1 on failure.
        let cpu = unsafe { libc::sched_getcpu() };
        u32::try_from(cpu).ok()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

/// How many threads the hardware can run at the same instant.
pub fn logical_cpus() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

pub fn platform() -> String {
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}
