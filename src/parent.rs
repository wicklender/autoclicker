//! Ties a clicker started by the GUI to the GUI's lifetime.

use std::os::unix::process::parent_id;

/// Set by the GUI on the child it starts; holds the GUI's process id.
pub const PARENT_PID_ENV: &str = "THECLICKER_PARENT_PID";

/// When started by the GUI, asks the kernel to kill this process as soon as the
/// GUI goes away, however it dies. Does nothing otherwise.
pub fn die_with_parent_if_requested() {
    let Ok(parent) = std::env::var(PARENT_PID_ENV) else {
        return;
    };

    let signal = nix::libc::SIGKILL as nix::libc::c_ulong;
    // SAFETY: PR_SET_PDEATHSIG takes a signal number and touches no memory.
    let result = unsafe { nix::libc::prctl(nix::libc::PR_SET_PDEATHSIG, signal) };

    // If the GUI died before prctl took effect, our parent has already changed.
    if result != 0 || parent.parse::<u32>() != Ok(parent_id()) {
        eprintln!("The GUI that started this clicker is gone. Exiting.");
        std::process::exit(7);
    }

    // Started through /proc/self/exe, so the kernel named the process "exe".
    // SAFETY: the pointer is a NUL-terminated string that outlives the call.
    unsafe { nix::libc::prctl(nix::libc::PR_SET_NAME, c"theclicker".as_ptr()) };
}
