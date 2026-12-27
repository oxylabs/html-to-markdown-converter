//! The only unsafe code of the C interface: reading the caller's buffers, writing a length for
//! it, and borrowing and freeing a result.

use crate::HtmResult;

/// The `len` bytes at `ptr`: empty for a length of 0, whatever the pointer; `None` for NULL
/// with a length above 0, or a length no buffer can have.
///
/// # Safety
///
/// Unless `len` is 0 or `ptr` is NULL, `ptr` points to `len` readable bytes that nothing
/// changes while the returned slice lives.
pub(crate) unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() || isize::try_from(len).is_err() {
        return None;
    }
    // SAFETY: `ptr` is not NULL and, by the caller's contract, points to `len` readable bytes
    // that do not change while the slice lives; `len` is at most `isize::MAX`, and bytes need no
    // alignment.
    Some(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// `text` for the caller: its start, with its length stored in `*out_len`. NULL, with 0 stored,
/// for no text; NULL, with nothing stored, when `out_len` is NULL.
///
/// # Safety
///
/// `out_len` is NULL or points to a writable, aligned `size_t`, which may be uninitialized: it
/// is written, never read.
pub(crate) unsafe fn out_str(text: Option<&str>, out_len: *mut usize) -> *const u8 {
    if out_len.is_null() {
        return std::ptr::null();
    }
    let (len, start) = text.map_or((0, std::ptr::null()), |text| (text.len(), text.as_ptr()));
    // SAFETY: by the caller's contract, `out_len` is valid for writes and aligned.
    unsafe { out_len.write(len) };
    start
}

/// The result at `ptr`; `None` for NULL.
///
/// # Safety
///
/// `ptr` is NULL or a result from this library that is not freed while the borrow lives.
pub(crate) unsafe fn result<'a>(ptr: *const HtmResult) -> Option<&'a HtmResult> {
    // SAFETY: by the caller's contract, `ptr` is NULL (giving `None`) or came from
    // `Box::into_raw` in this library and is still live; results are never changed, so shared
    // borrows from many threads are sound.
    unsafe { ptr.as_ref() }
}

/// Frees the result at `ptr`; NULL is ignored.
///
/// # Safety
///
/// `ptr` is NULL or a result from this library that is not yet freed and that no other thread
/// uses.
pub(crate) unsafe fn free(ptr: *mut HtmResult) {
    if !ptr.is_null() {
        // SAFETY: by the caller's contract, `ptr` came from `Box::into_raw` in this library, is
        // freed only now, and is borrowed nowhere else.
        drop(unsafe { Box::from_raw(ptr) });
    }
}
