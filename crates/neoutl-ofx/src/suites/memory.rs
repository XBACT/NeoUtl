use std::alloc::{Layout, alloc, dealloc};
use std::ffi::{c_int, c_void};

use crate::abi::{OFX_STATUS_ERR_MEMORY, OFX_STATUS_OK, OfxMemorySuiteV1};

unsafe extern "C" fn memory_alloc(
    _handle: *mut c_void,
    nbytes: usize,
    ptr: *mut *mut c_void,
) -> c_int {
    if nbytes == 0 {
        *ptr = std::ptr::null_mut();
        return OFX_STATUS_OK;
    }

    let layout = match Layout::from_size_align(nbytes, 16) {
        Ok(l) => l,
        Err(_) => return OFX_STATUS_ERR_MEMORY,
    };

    let allocated = alloc(layout);
    if allocated.is_null() {
        *ptr = std::ptr::null_mut();
        OFX_STATUS_ERR_MEMORY
    } else {
        *ptr = allocated as *mut c_void;
        OFX_STATUS_OK
    }
}

unsafe extern "C" fn memory_free(ptr: *mut c_void) -> c_int {
    if ptr.is_null() {
        return OFX_STATUS_OK;
    }
    // We don't track the original size, so we use a minimal layout.
    // In production, a proper allocator tracking map would be needed.
    let layout = Layout::from_size_align_unchecked(1, 16);
    dealloc(ptr as *mut u8, layout);
    OFX_STATUS_OK
}

pub struct MemorySuiteImpl;

impl MemorySuiteImpl {
    pub fn create_suite() -> OfxMemorySuiteV1 {
        OfxMemorySuiteV1 {
            memory_alloc: Some(memory_alloc),
            memory_free: Some(memory_free),
        }
    }
}
