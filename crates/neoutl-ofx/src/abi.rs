//! Raw C ABI definitions for the OpenFX standard.
//!
//! These types mirror the OFX C headers and are used for direct FFI
//! communication with OFX plugin DLLs.

use std::ffi::{c_char, c_int, c_void};

// ---- Status codes ----

pub const OFX_STATUS_OK: c_int = 0;
pub const OFX_STATUS_FAILED: c_int = 1;
pub const OFX_STATUS_ERR_FATAL: c_int = 2;
pub const OFX_STATUS_ERR_UNKNOWN: c_int = 3;
pub const OFX_STATUS_ERR_MISSING_HOST_FEATURE: c_int = 4;
pub const OFX_STATUS_ERR_UNSUPPORTED: c_int = 5;
pub const OFX_STATUS_ERR_EXISTS: c_int = 6;
pub const OFX_STATUS_ERR_FORMAT: c_int = 7;
pub const OFX_STATUS_ERR_MEMORY: c_int = 8;
pub const OFX_STATUS_ERR_BAD_HANDLE: c_int = 9;
pub const OFX_STATUS_ERR_BAD_INDEX: c_int = 10;
pub const OFX_STATUS_ERR_VALUE: c_int = 11;
pub const OFX_STATUS_REPLY_YES: c_int = 12;
pub const OFX_STATUS_REPLY_NO: c_int = 13;
pub const OFX_STATUS_REPLY_DEFAULT: c_int = 14;

// ---- Action names ----

pub const OFX_ACTION_LOAD: &[u8] = b"OfxActionLoad\0";
pub const OFX_ACTION_UNLOAD: &[u8] = b"OfxActionUnload\0";
pub const OFX_ACTION_DESCRIBE: &[u8] = b"OfxActionDescribe\0";
pub const OFX_ACTION_DESCRIBE_IN_CONTEXT: &[u8] = b"OfxImageEffectActionDescribeInContext\0";
pub const OFX_ACTION_CREATE_INSTANCE: &[u8] = b"OfxActionCreateInstance\0";
pub const OFX_ACTION_DESTROY_INSTANCE: &[u8] = b"OfxActionDestroyInstance\0";
pub const OFX_IMAGE_EFFECT_ACTION_RENDER: &[u8] = b"OfxImageEffectActionRender\0";
pub const OFX_IMAGE_EFFECT_ACTION_GET_REGIONS_OF_INTEREST: &[u8] =
    b"OfxImageEffectActionGetRegionsOfInterest\0";
pub const OFX_IMAGE_EFFECT_ACTION_IS_IDENTITY: &[u8] = b"OfxImageEffectActionIsIdentity\0";
pub const OFX_IMAGE_EFFECT_ACTION_GET_CLIP_PREFERENCES: &[u8] =
    b"OfxImageEffectActionGetClipPreferences\0";

// ---- Suite names ----

pub const OFX_PROPERTY_SUITE: &[u8] = b"OfxPropertySuite\0";
pub const OFX_PARAMETER_SUITE: &[u8] = b"OfxParameterSuite\0";
pub const OFX_IMAGE_EFFECT_SUITE: &[u8] = b"OfxImageEffectSuite\0";
pub const OFX_MEMORY_SUITE: &[u8] = b"OfxMemorySuite\0";
pub const OFX_MULTI_THREAD_SUITE: &[u8] = b"OfxMultiThreadSuite\0";
pub const OFX_MESSAGE_SUITE: &[u8] = b"OfxMessageSuite\0";

// ---- Property keys ----

pub const OFX_PROP_TYPE: &[u8] = b"OfxPropType\0";
pub const OFX_PROP_NAME: &[u8] = b"OfxPropName\0";
pub const OFX_PROP_LABEL: &[u8] = b"OfxPropLabel\0";
pub const OFX_PROP_API_VERSION: &[u8] = b"OfxPropAPIVersion\0";
pub const OFX_IMAGE_EFFECT_PROP_SUPPORTED_CONTEXTS: &[u8] =
    b"OfxImageEffectPropSupportedContexts\0";
pub const OFX_IMAGE_EFFECT_PROP_SUPPORTED_PIXEL_DEPTHS: &[u8] =
    b"OfxImageEffectPropSupportedPixelDepths\0";

// ---- Context strings ----

pub const OFX_IMAGE_EFFECT_CONTEXT_FILTER: &[u8] = b"OfxImageEffectContextFilter\0";
pub const OFX_IMAGE_EFFECT_CONTEXT_GENERAL: &[u8] = b"OfxImageEffectContextGeneral\0";
pub const OFX_IMAGE_EFFECT_CONTEXT_GENERATOR: &[u8] = b"OfxImageEffectContextGenerator\0";
pub const OFX_IMAGE_EFFECT_CONTEXT_TRANSITION: &[u8] = b"OfxImageEffectContextTransition\0";

// ---- Core C structures ----

/// The host descriptor passed to every plugin.
#[repr(C)]
pub struct OfxHostStruct {
    /// Handle to the host's property set.
    pub host: *mut c_void,
    /// Function to fetch a named suite at a given version.
    pub fetch_suite: Option<
        unsafe extern "C" fn(
            host: *const OfxHostStruct,
            suite_name: *const c_char,
            suite_version: c_int,
        ) -> *const c_void,
    >,
}

/// The plugin struct exported by each OFX plugin.
#[repr(C)]
pub struct OfxPlugin {
    /// API this plugin implements (e.g., "OfxImageEffectPluginAPI").
    pub plugin_api: *const c_char,
    /// API version.
    pub api_version: c_int,
    /// Unique identifier string.
    pub plugin_identifier: *const c_char,
    /// Major version.
    pub plugin_version_major: c_int,
    /// Minor version.
    pub plugin_version_minor: c_int,
    /// Called by the host to give the plugin the host struct.
    pub set_host: Option<unsafe extern "C" fn(plugin: *mut OfxPlugin, host: *const OfxHostStruct)>,
    /// The main entry point for all actions.
    pub main_entry: Option<
        unsafe extern "C" fn(
            action: *const c_char,
            handle: *const c_void,
            in_args: *const c_void,
            out_args: *mut c_void,
        ) -> c_int,
    >,
}

// ---- Suite structs ----

/// OfxPropertySuiteV1 — property get/set operations.
#[repr(C)]
pub struct OfxPropertySuiteV1 {
    pub prop_set_pointer: Option<
        unsafe extern "C" fn(
            properties: *mut c_void,
            property: *const c_char,
            index: c_int,
            value: *mut c_void,
        ) -> c_int,
    >,
    pub prop_set_string: Option<
        unsafe extern "C" fn(
            properties: *mut c_void,
            property: *const c_char,
            index: c_int,
            value: *const c_char,
        ) -> c_int,
    >,
    pub prop_set_double: Option<
        unsafe extern "C" fn(
            properties: *mut c_void,
            property: *const c_char,
            index: c_int,
            value: f64,
        ) -> c_int,
    >,
    pub prop_set_int: Option<
        unsafe extern "C" fn(
            properties: *mut c_void,
            property: *const c_char,
            index: c_int,
            value: c_int,
        ) -> c_int,
    >,
    pub prop_get_pointer: Option<
        unsafe extern "C" fn(
            properties: *mut c_void,
            property: *const c_char,
            index: c_int,
            value: *mut *mut c_void,
        ) -> c_int,
    >,
    pub prop_get_string: Option<
        unsafe extern "C" fn(
            properties: *mut c_void,
            property: *const c_char,
            index: c_int,
            value: *mut *const c_char,
        ) -> c_int,
    >,
    pub prop_get_double: Option<
        unsafe extern "C" fn(
            properties: *mut c_void,
            property: *const c_char,
            index: c_int,
            value: *mut f64,
        ) -> c_int,
    >,
    pub prop_get_int: Option<
        unsafe extern "C" fn(
            properties: *mut c_void,
            property: *const c_char,
            index: c_int,
            value: *mut c_int,
        ) -> c_int,
    >,
    pub prop_get_dimension: Option<
        unsafe extern "C" fn(
            properties: *mut c_void,
            property: *const c_char,
            count: *mut c_int,
        ) -> c_int,
    >,
    pub prop_reset: Option<
        unsafe extern "C" fn(properties: *mut c_void, property: *const c_char) -> c_int,
    >,
}

/// OfxMemorySuiteV1 — memory allocation.
#[repr(C)]
pub struct OfxMemorySuiteV1 {
    pub memory_alloc:
        Option<unsafe extern "C" fn(handle: *mut c_void, nbytes: usize, ptr: *mut *mut c_void) -> c_int>,
    pub memory_free: Option<unsafe extern "C" fn(ptr: *mut c_void) -> c_int>,
}

/// OfxMultiThreadSuiteV1 — threading support.
#[repr(C)]
pub struct OfxMultiThreadSuiteV1 {
    pub multi_thread: Option<
        unsafe extern "C" fn(
            func: Option<unsafe extern "C" fn(thread_index: c_int, thread_max: c_int, custom_arg: *mut c_void)>,
            n_threads: c_int,
            custom_arg: *mut c_void,
        ) -> c_int,
    >,
    pub multi_thread_num_cpus:
        Option<unsafe extern "C" fn(n_cpus: *mut c_int) -> c_int>,
    pub multi_thread_index:
        Option<unsafe extern "C" fn(thread_index: *mut c_int) -> c_int>,
    pub multi_thread_is_spawned_thread:
        Option<unsafe extern "C" fn() -> c_int>,
    pub mutex_create:
        Option<unsafe extern "C" fn(mutex: *mut *mut c_void, lock_count: c_int) -> c_int>,
    pub mutex_destroy: Option<unsafe extern "C" fn(mutex: *mut c_void) -> c_int>,
    pub mutex_lock: Option<unsafe extern "C" fn(mutex: *mut c_void) -> c_int>,
    pub mutex_unlock: Option<unsafe extern "C" fn(mutex: *mut c_void) -> c_int>,
    pub mutex_try_lock: Option<unsafe extern "C" fn(mutex: *mut c_void) -> c_int>,
}

// ---- DLL export function types ----

/// `int OfxGetNumberOfPlugins(void)`
pub type OfxGetNumberOfPluginsFn = unsafe extern "C" fn() -> c_int;

/// `OfxPlugin* OfxGetPlugin(int nth)`
pub type OfxGetPluginFn = unsafe extern "C" fn(nth: c_int) -> *mut OfxPlugin;
