//! Returns freed memory to the operating system.

/// Gives memory the app has already freed back to the system.
///
/// glibc keeps freed blocks for reuse, so without this a sleeping or closed document would still
/// count as used memory. Does nothing on systems without glibc.
pub fn release_unused() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        // SAFETY: malloc_trim takes no pointers, only touches free blocks and is thread-safe.
        unsafe {
            malloc_trim(0);
        }
    }
}
