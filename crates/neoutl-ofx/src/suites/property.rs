use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};

use parking_lot::RwLock;
use tracing::trace;

use crate::abi::{OFX_STATUS_ERR_BAD_INDEX, OFX_STATUS_ERR_UNKNOWN, OFX_STATUS_OK, OfxPropertySuiteV1};

/// Internal storage for an OFX property value.
#[derive(Debug, Clone)]
pub enum PropertyValue {
    Int(Vec<i32>),
    Double(Vec<f64>),
    String(Vec<CString>),
    Pointer(Vec<*mut c_void>),
}

/// A map of property name → values, implementing the OFX PropertySuite.
pub struct PropertyMap {
    props: RwLock<HashMap<String, PropertyValue>>,
}

impl PropertyMap {
    pub fn new() -> Self {
        Self {
            props: RwLock::new(HashMap::new()),
        }
    }

    pub fn set_string(&self, key: &str, index: usize, value: &str) {
        let mut props = self.props.write();
        let entry = props
            .entry(key.to_string())
            .or_insert_with(|| PropertyValue::String(Vec::new()));
        if let PropertyValue::String(vec) = entry {
            while vec.len() <= index {
                vec.push(CString::default());
            }
            vec[index] = CString::new(value).unwrap_or_default();
        }
    }

    pub fn set_int(&self, key: &str, index: usize, value: i32) {
        let mut props = self.props.write();
        let entry = props
            .entry(key.to_string())
            .or_insert_with(|| PropertyValue::Int(Vec::new()));
        if let PropertyValue::Int(vec) = entry {
            while vec.len() <= index {
                vec.push(0);
            }
            vec[index] = value;
        }
    }

    pub fn set_double(&self, key: &str, index: usize, value: f64) {
        let mut props = self.props.write();
        let entry = props
            .entry(key.to_string())
            .or_insert_with(|| PropertyValue::Double(Vec::new()));
        if let PropertyValue::Double(vec) = entry {
            while vec.len() <= index {
                vec.push(0.0);
            }
            vec[index] = value;
        }
    }

    pub fn set_pointer(&self, key: &str, index: usize, value: *mut c_void) {
        let mut props = self.props.write();
        let entry = props
            .entry(key.to_string())
            .or_insert_with(|| PropertyValue::Pointer(Vec::new()));
        if let PropertyValue::Pointer(vec) = entry {
            while vec.len() <= index {
                vec.push(std::ptr::null_mut());
            }
            vec[index] = value;
        }
    }

    pub fn get_int(&self, key: &str, index: usize) -> Option<i32> {
        let props = self.props.read();
        match props.get(key)? {
            PropertyValue::Int(vec) => vec.get(index).copied(),
            _ => None,
        }
    }

    pub fn get_double(&self, key: &str, index: usize) -> Option<f64> {
        let props = self.props.read();
        match props.get(key)? {
            PropertyValue::Double(vec) => vec.get(index).copied(),
            _ => None,
        }
    }

    pub fn get_string(&self, key: &str, index: usize) -> Option<CString> {
        let props = self.props.read();
        match props.get(key)? {
            PropertyValue::String(vec) => vec.get(index).cloned(),
            _ => None,
        }
    }

    pub fn get_pointer(&self, key: &str, index: usize) -> Option<*mut c_void> {
        let props = self.props.read();
        match props.get(key)? {
            PropertyValue::Pointer(vec) => vec.get(index).copied(),
            _ => None,
        }
    }

    pub fn dimension(&self, key: &str) -> Option<usize> {
        let props = self.props.read();
        match props.get(key)? {
            PropertyValue::Int(v) => Some(v.len()),
            PropertyValue::Double(v) => Some(v.len()),
            PropertyValue::String(v) => Some(v.len()),
            PropertyValue::Pointer(v) => Some(v.len()),
        }
    }
}

impl Default for PropertyMap {
    fn default() -> Self {
        Self::new()
    }
}

// SAFETY: PropertyMap is internally synchronized with RwLock.
unsafe impl Send for PropertyMap {}
unsafe impl Sync for PropertyMap {}

// ---- C callback implementations for OfxPropertySuiteV1 ----

unsafe fn get_props<'a>(handle: *mut c_void) -> Option<&'a PropertyMap> {
    if handle.is_null() {
        return None;
    }
    Some(&*(handle as *const PropertyMap))
}

unsafe fn key_str(property: *const c_char) -> Option<String> {
    if property.is_null() {
        return None;
    }
    CStr::from_ptr(property).to_str().ok().map(String::from)
}

unsafe extern "C" fn prop_set_pointer(
    properties: *mut c_void,
    property: *const c_char,
    index: c_int,
    value: *mut c_void,
) -> c_int {
    let Some(props) = get_props(properties) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    let Some(key) = key_str(property) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    trace!(key = %key, index, "propSetPointer");
    props.set_pointer(&key, index as usize, value);
    OFX_STATUS_OK
}

unsafe extern "C" fn prop_set_string(
    properties: *mut c_void,
    property: *const c_char,
    index: c_int,
    value: *const c_char,
) -> c_int {
    let Some(props) = get_props(properties) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    let Some(key) = key_str(property) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    let val = if value.is_null() {
        ""
    } else {
        CStr::from_ptr(value).to_str().unwrap_or("")
    };
    trace!(key = %key, index, val, "propSetString");
    props.set_string(&key, index as usize, val);
    OFX_STATUS_OK
}

unsafe extern "C" fn prop_set_double(
    properties: *mut c_void,
    property: *const c_char,
    index: c_int,
    value: f64,
) -> c_int {
    let Some(props) = get_props(properties) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    let Some(key) = key_str(property) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    trace!(key = %key, index, value, "propSetDouble");
    props.set_double(&key, index as usize, value);
    OFX_STATUS_OK
}

unsafe extern "C" fn prop_set_int(
    properties: *mut c_void,
    property: *const c_char,
    index: c_int,
    value: c_int,
) -> c_int {
    let Some(props) = get_props(properties) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    let Some(key) = key_str(property) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    trace!(key = %key, index, value, "propSetInt");
    props.set_int(&key, index as usize, value);
    OFX_STATUS_OK
}

unsafe extern "C" fn prop_get_pointer(
    properties: *mut c_void,
    property: *const c_char,
    index: c_int,
    value: *mut *mut c_void,
) -> c_int {
    let Some(props) = get_props(properties) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    let Some(key) = key_str(property) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    match props.get_pointer(&key, index as usize) {
        Some(ptr) => {
            *value = ptr;
            OFX_STATUS_OK
        }
        None => OFX_STATUS_ERR_BAD_INDEX,
    }
}

unsafe extern "C" fn prop_get_string(
    properties: *mut c_void,
    property: *const c_char,
    index: c_int,
    value: *mut *const c_char,
) -> c_int {
    let Some(props) = get_props(properties) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    let Some(key) = key_str(property) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    match props.get_string(&key, index as usize) {
        Some(s) => {
            *value = s.as_ptr();
            std::mem::forget(s); // Caller must not free this
            OFX_STATUS_OK
        }
        None => OFX_STATUS_ERR_BAD_INDEX,
    }
}

unsafe extern "C" fn prop_get_double(
    properties: *mut c_void,
    property: *const c_char,
    index: c_int,
    value: *mut f64,
) -> c_int {
    let Some(props) = get_props(properties) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    let Some(key) = key_str(property) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    match props.get_double(&key, index as usize) {
        Some(v) => {
            *value = v;
            OFX_STATUS_OK
        }
        None => OFX_STATUS_ERR_BAD_INDEX,
    }
}

unsafe extern "C" fn prop_get_int(
    properties: *mut c_void,
    property: *const c_char,
    index: c_int,
    value: *mut c_int,
) -> c_int {
    let Some(props) = get_props(properties) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    let Some(key) = key_str(property) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    match props.get_int(&key, index as usize) {
        Some(v) => {
            *value = v;
            OFX_STATUS_OK
        }
        None => OFX_STATUS_ERR_BAD_INDEX,
    }
}

unsafe extern "C" fn prop_get_dimension(
    properties: *mut c_void,
    property: *const c_char,
    count: *mut c_int,
) -> c_int {
    let Some(props) = get_props(properties) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    let Some(key) = key_str(property) else {
        return OFX_STATUS_ERR_UNKNOWN;
    };
    match props.dimension(&key) {
        Some(dim) => {
            *count = dim as c_int;
            OFX_STATUS_OK
        }
        None => {
            *count = 0;
            OFX_STATUS_OK
        }
    }
}

unsafe extern "C" fn prop_reset(properties: *mut c_void, _property: *const c_char) -> c_int {
    if properties.is_null() {
        return OFX_STATUS_ERR_UNKNOWN;
    }
    // TODO: Reset to default
    OFX_STATUS_OK
}

/// Build the static OfxPropertySuiteV1 function table.
pub fn create_property_suite() -> OfxPropertySuiteV1 {
    OfxPropertySuiteV1 {
        prop_set_pointer: Some(prop_set_pointer),
        prop_set_string: Some(prop_set_string),
        prop_set_double: Some(prop_set_double),
        prop_set_int: Some(prop_set_int),
        prop_get_pointer: Some(prop_get_pointer),
        prop_get_string: Some(prop_get_string),
        prop_get_double: Some(prop_get_double),
        prop_get_int: Some(prop_get_int),
        prop_get_dimension: Some(prop_get_dimension),
        prop_reset: Some(prop_reset),
    }
}
