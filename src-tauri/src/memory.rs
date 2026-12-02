//! Whether the Mac is short of memory, as the kernel sees it.
//!
//! Idle models are kept loaded for a long time so the next dictation starts
//! warm. That is only fair while nothing else needs the memory: under
//! pressure they go after the short limit (see
//! [`crate::settings::ModelUnloadTimeout::idle_limit`]).

/// The kernel's level from this one up counts as short of memory. The levels
/// are 1 (normal), 2 (warning) and 4 (critical).
const WARNING: u32 = 2;

/// The kernel's memory pressure level, or `None` where it has none to give.
#[cfg(target_os = "macos")]
fn pressure_level() -> Option<u32> {
    let mut level: u32 = 0;
    let mut size = std::mem::size_of::<u32>();
    // SAFETY: the name is NUL-terminated, and `level` and `size` describe one
    // `u32` that outlives the call.
    let status = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            (&raw mut level).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (status == 0).then_some(level)
}

#[cfg(not(target_os = "macos"))]
fn pressure_level() -> Option<u32> {
    None
}

/// Whether the system is short of memory right now. Says no when it can't
/// tell.
pub fn is_tight() -> bool {
    pressure_level().is_some_and(|level| level >= WARNING)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_kernel_reports_a_known_level() {
        let level = pressure_level().expect("a pressure level");
        assert!(matches!(level, 1 | 2 | 4), "unknown level {level}");
    }
}
