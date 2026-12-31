//! Even libarchive's UTF-8 APIs convert member names through LC_CTYPE.
//! Rust starts in the C locale. Only switch the calling thread for the native operation.
use std::{io, ptr};

pub(in crate::archive) fn with_utf8<T>(operation: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    struct Restore {
        previous: libc::locale_t,
        current: libc::locale_t,
    }

    impl Drop for Restore {
        fn drop(&mut self) {
            // SAFETY: The guard stays on this thread. Nested calls restore in reverse order.
            unsafe {
                if !libc::uselocale(self.previous).is_null() {
                    libc::freelocale(self.current);
                }
            }
        }
    }

    // SAFETY: newlocale owns a fresh locale. The guard keeps it alive until the
    // previous locale is restored, including on early return or panic.
    let _restore = unsafe {
        let current = libc::newlocale(libc::LC_CTYPE_MASK, c"C.UTF-8".as_ptr(), ptr::null_mut());
        if current.is_null() {
            return Err(io::Error::last_os_error());
        }
        let previous = libc::uselocale(current);
        if previous.is_null() {
            let error = io::Error::last_os_error();
            libc::freelocale(current);
            return Err(error);
        }
        Restore { previous, current }
    };
    operation()
}

#[test]
fn restores_thread_locale_after_nested_archive_error() {
    // A null argument queries the current thread's locale without changing it.
    let current = || unsafe { libc::uselocale(ptr::null_mut()) };
    let before = current();
    with_utf8(|| {
        let outer = current();
        let result = with_utf8(|| Err::<(), _>(io::ErrorKind::Interrupted.into()));
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert_eq!(current(), outer);
        Ok(())
    })
    .unwrap();
    assert_eq!(current(), before);
}
