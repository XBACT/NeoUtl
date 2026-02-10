use std::ffi::{CStr, c_char, c_int, c_void};
use std::pin::Pin;

use tracing::{debug, warn};

use crate::abi::*;
use crate::suites::memory::MemorySuiteImpl;
use crate::suites::multithread::MultiThreadSuiteImpl;
use crate::suites::property::{PropertyMap, create_property_suite};

/// The OFX host — manages suites and handles plugin lifecycle.
pub struct OfxHost {
    /// The C struct passed to plugins.
    host_struct: Pin<Box<OfxHostStruct>>,
    /// Host properties (name, API version, etc.).
    host_properties: Pin<Box<PropertyMap>>,
    // Suite instances — kept alive for the lifetime of the host.
    _property_suite: Pin<Box<OfxPropertySuiteV1>>,
    _memory_suite: Pin<Box<OfxMemorySuiteV1>>,
    _multithread_suite: Pin<Box<OfxMultiThreadSuiteV1>>,
}

// SAFETY: The OfxHost is designed to be shared across threads.
// The internal PropertyMap uses RwLock, and the suite function pointers
// are stateless (all state is passed via handles).
unsafe impl Send for OfxHost {}
unsafe impl Sync for OfxHost {}

impl OfxHost {
    pub fn new() -> Self {
        let host_properties = Box::pin(PropertyMap::new());
        host_properties.set_string("OfxPropName", 0, "NeoUtl");
        host_properties.set_string("OfxPropLabel", 0, "NeoUtl Video Editor");
        host_properties.set_int("OfxPropAPIVersion", 0, 1);
        host_properties.set_int("OfxPropAPIVersion", 1, 4);

        let property_suite = Box::pin(create_property_suite());
        let memory_suite = Box::pin(MemorySuiteImpl::create_suite());
        let multithread_suite = Box::pin(MultiThreadSuiteImpl::create_suite());

        // Build the C struct — fetch_suite is a global callback
        let host_struct = Box::pin(OfxHostStruct {
            host: &*host_properties as *const PropertyMap as *mut c_void,
            fetch_suite: Some(Self::fetch_suite_callback),
        });

        Self {
            host_struct,
            host_properties,
            _property_suite: property_suite,
            _memory_suite: memory_suite,
            _multithread_suite: multithread_suite,
        }
    }

    /// Get a raw pointer to the OfxHostStruct for passing to plugins.
    pub fn as_raw(&self) -> *const OfxHostStruct {
        &*self.host_struct as *const OfxHostStruct
    }

    /// The fetch_suite callback invoked by plugins to obtain suite function tables.
    ///
    /// SAFETY: This is called from C plugin code. The host pointer must be valid.
    unsafe extern "C" fn fetch_suite_callback(
        _host: *const OfxHostStruct,
        suite_name: *const c_char,
        suite_version: c_int,
    ) -> *const c_void {
        if suite_name.is_null() {
            return std::ptr::null();
        }

        let name = CStr::from_ptr(suite_name).to_string_lossy();
        debug!(suite = %name, version = suite_version, "Plugin requested suite");

        // Match suite name to our implementations.
        // We return static references to our suite structs.
        // This is safe because the suite structs live as long as the OfxHost.
        match name.as_ref() {
            "OfxPropertySuite" => {
                if suite_version == 1 {
                    // Return a pointer to a static property suite.
                    // In a real implementation, this would reference the host's
                    // pinned suite instance. For now, create on demand.
                    static PROP_SUITE: std::sync::OnceLock<OfxPropertySuiteV1> =
                        std::sync::OnceLock::new();
                    let suite = PROP_SUITE.get_or_init(create_property_suite);
                    return suite as *const OfxPropertySuiteV1 as *const c_void;
                }
            }
            "OfxMemorySuite" => {
                if suite_version == 1 {
                    static MEM_SUITE: std::sync::OnceLock<OfxMemorySuiteV1> =
                        std::sync::OnceLock::new();
                    let suite = MEM_SUITE.get_or_init(MemorySuiteImpl::create_suite);
                    return suite as *const OfxMemorySuiteV1 as *const c_void;
                }
            }
            "OfxMultiThreadSuite" => {
                if suite_version == 1 {
                    static MT_SUITE: std::sync::OnceLock<OfxMultiThreadSuiteV1> =
                        std::sync::OnceLock::new();
                    let suite = MT_SUITE.get_or_init(MultiThreadSuiteImpl::create_suite);
                    return suite as *const OfxMultiThreadSuiteV1 as *const c_void;
                }
            }
            _ => {
                warn!(suite = %name, version = suite_version, "Unknown suite requested");
            }
        }

        std::ptr::null()
    }

    /// Access the host properties.
    pub fn properties(&self) -> &PropertyMap {
        &self.host_properties
    }
}

impl Default for OfxHost {
    fn default() -> Self {
        Self::new()
    }
}
