use std::ffi::{c_int, c_void};

use crate::abi::{OFX_STATUS_OK, OfxMultiThreadSuiteV1};

unsafe extern "C" fn multi_thread(
    func: Option<
        unsafe extern "C" fn(thread_index: c_int, thread_max: c_int, custom_arg: *mut c_void),
    >,
    n_threads: c_int,
    custom_arg: *mut c_void,
) -> c_int {
    let Some(func) = func else {
        return OFX_STATUS_OK;
    };

    let n = n_threads.max(1) as usize;

    if n == 1 {
        // Single-threaded path
        func(0, 1, custom_arg);
    } else {
        // Multi-threaded via rayon-style scoped threads
        // SAFETY: The custom_arg pointer is valid for the duration of this call
        // per OFX specification.
        let arg_ptr = custom_arg as usize; // Convert to usize for Send
        std::thread::scope(|s| {
            for i in 0..n {
                s.spawn(move || {
                    func(i as c_int, n as c_int, arg_ptr as *mut c_void);
                });
            }
        });
    }

    OFX_STATUS_OK
}

unsafe extern "C" fn multi_thread_num_cpus(n_cpus: *mut c_int) -> c_int {
    *n_cpus = std::thread::available_parallelism()
        .map(|n| n.get() as c_int)
        .unwrap_or(1);
    OFX_STATUS_OK
}

unsafe extern "C" fn multi_thread_index(thread_index: *mut c_int) -> c_int {
    // In a real implementation, this would use thread-local storage.
    *thread_index = 0;
    OFX_STATUS_OK
}

unsafe extern "C" fn multi_thread_is_spawned_thread() -> c_int {
    0 // Not a spawned thread (main thread)
}

unsafe extern "C" fn mutex_create(mutex: *mut *mut c_void, _lock_count: c_int) -> c_int {
    let m = Box::new(parking_lot::Mutex::new(()));
    *mutex = Box::into_raw(m) as *mut c_void;
    OFX_STATUS_OK
}

unsafe extern "C" fn mutex_destroy(mutex: *mut c_void) -> c_int {
    if !mutex.is_null() {
        drop(Box::from_raw(mutex as *mut parking_lot::Mutex<()>));
    }
    OFX_STATUS_OK
}

unsafe extern "C" fn mutex_lock(mutex: *mut c_void) -> c_int {
    if !mutex.is_null() {
        let m = &*(mutex as *const parking_lot::Mutex<()>);
        std::mem::forget(m.lock());
    }
    OFX_STATUS_OK
}

unsafe extern "C" fn mutex_unlock(mutex: *mut c_void) -> c_int {
    if !mutex.is_null() {
        let m = &*(mutex as *const parking_lot::Mutex<()>);
        // SAFETY: We assume the mutex is currently locked.
        m.force_unlock();
    }
    OFX_STATUS_OK
}

unsafe extern "C" fn mutex_try_lock(mutex: *mut c_void) -> c_int {
    if !mutex.is_null() {
        let m = &*(mutex as *const parking_lot::Mutex<()>);
        if let Some(guard) = m.try_lock() {
            std::mem::forget(guard);
            return OFX_STATUS_OK;
        }
    }
    1 // Failed to lock
}

pub struct MultiThreadSuiteImpl;

impl MultiThreadSuiteImpl {
    pub fn create_suite() -> OfxMultiThreadSuiteV1 {
        OfxMultiThreadSuiteV1 {
            multi_thread: Some(multi_thread),
            multi_thread_num_cpus: Some(multi_thread_num_cpus),
            multi_thread_index: Some(multi_thread_index),
            multi_thread_is_spawned_thread: Some(multi_thread_is_spawned_thread),
            mutex_create: Some(mutex_create),
            mutex_destroy: Some(mutex_destroy),
            mutex_lock: Some(mutex_lock),
            mutex_unlock: Some(mutex_unlock),
            mutex_try_lock: Some(mutex_try_lock),
        }
    }
}
