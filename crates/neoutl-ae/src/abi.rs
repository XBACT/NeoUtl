//! Raw C ABI definitions for After Effects plugin compatibility.
//!
//! These types mirror the AE SDK structures used by effect plugins (AEF).
//! Only the subset needed for basic filter/effect compatibility is defined.

use std::ffi::{c_char, c_int, c_void};

// ---- PF_Cmd selectors ----

pub const PF_CMD_ABOUT: c_int = 0;
pub const PF_CMD_GLOBAL_SETUP: c_int = 1;
pub const PF_CMD_GLOBAL_SETDOWN: c_int = 2;
pub const PF_CMD_PARAMS_SETUP: c_int = 3;
pub const PF_CMD_SEQUENCE_SETUP: c_int = 4;
pub const PF_CMD_SEQUENCE_SETDOWN: c_int = 5;
pub const PF_CMD_SEQUENCE_RESETUP: c_int = 6;
pub const PF_CMD_FRAME_SETUP: c_int = 7;
pub const PF_CMD_FRAME_SETDOWN: c_int = 8;
pub const PF_CMD_RENDER: c_int = 9;
pub const PF_CMD_USER_CHANGED_PARAM: c_int = 10;
pub const PF_CMD_UPDATE_PARAMS_UI: c_int = 11;

// ---- PF_Err error codes ----

pub const PF_ERR_NONE: c_int = 0;
pub const PF_ERR_OUT_OF_MEMORY: c_int = 4;
pub const PF_ERR_INTERNAL_STRUCT_DAMAGED: c_int = 512;
pub const PF_ERR_INVALID_INDEX: c_int = 513;
pub const PF_ERR_UNRECOGNIZED_PARAM_TYPE: c_int = 514;
pub const PF_ERR_INVALID_CALLBACK: c_int = 515;
pub const PF_ERR_BAD_CALLBACK_PARAM: c_int = 516;

// ---- PF_Quality ----

pub const PF_QUALITY_LO: c_int = 0;
pub const PF_QUALITY_HI: c_int = 1;

// ---- PF_ParamType ----

pub const PF_PARAM_RESERVED: c_int = -1;
pub const PF_PARAM_LAYER: c_int = 0;
pub const PF_PARAM_SLIDER: c_int = 2;
pub const PF_PARAM_FIX_SLIDER: c_int = 3;
pub const PF_PARAM_ANGLE: c_int = 4;
pub const PF_PARAM_CHECKBOX: c_int = 5;
pub const PF_PARAM_COLOR: c_int = 6;
pub const PF_PARAM_POINT: c_int = 7;
pub const PF_PARAM_POPUP: c_int = 8;
pub const PF_PARAM_FLOAT_SLIDER: c_int = 10;
pub const PF_PARAM_POINT_3D: c_int = 11;

// ---- Core structures ----

/// 8-bit pixel.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct PF_Pixel8 {
    pub alpha: u8,
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

/// 16-bit pixel.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct PF_Pixel16 {
    pub alpha: u16,
    pub red: u16,
    pub green: u16,
    pub blue: u16,
}

/// Float pixel.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct PF_PixelFloat {
    pub alpha: f32,
    pub red: f32,
    pub green: f32,
    pub blue: f32,
}

/// Rectangle.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct PF_Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Rational number (for time).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PF_RationalScale {
    pub num: i32,
    pub den: u32,
}

/// The effect "world" — a pixel buffer with metadata.
#[repr(C)]
pub struct PF_EffectWorld {
    pub world_flags: u32,
    pub width: i32,
    pub height: i32,
    pub rowbytes: i32,
    pub data: *mut u8,
    // AE normally has platform_data here, we simplify
}

/// PF_InData — the main input structure passed to the plugin on every call.
#[repr(C)]
pub struct PF_InData {
    /// Callback for interacting with the host.
    pub inter: PF_InteractCallbacks,
    /// Utility callbacks.
    pub utils: *mut c_void,
    /// Effect reference (opaque handle for host).
    pub effect_ref: *mut c_void,
    /// Render quality.
    pub quality: c_int,
    /// Version info.
    pub version_major: c_int,
    pub version_minor: c_int,
    pub version_patch: c_int,
    /// Current time.
    pub current_time: i32,
    pub time_step: i32,
    pub time_scale: i32,
    pub local_time_step: i32,
    /// Dimensions.
    pub width: i32,
    pub height: i32,
    pub extent_hint: PF_Rect,
    pub output_origin_x: i32,
    pub output_origin_y: i32,
    pub downsample_x_num: i32,
    pub downsample_x_den: i32,
    pub downsample_y_num: i32,
    pub downsample_y_den: i32,
    /// Pixel aspect ratio.
    pub pixel_aspect_ratio: PF_RationalScale,
    /// Source image.
    pub src: *mut PF_EffectWorld,
    /// Application-specific data.
    pub global_data: *mut c_void,
    pub sequence_data: *mut c_void,
    pub frame_data: *mut c_void,
}

/// PF_OutData — output from the plugin.
#[repr(C)]
pub struct PF_OutData {
    pub return_msg: [c_char; 256],
    pub width: i32,
    pub height: i32,
    pub origin_x: i32,
    pub origin_y: i32,
    pub out_flags: u32,
    pub out_flags2: u32,
    pub global_data: *mut c_void,
    pub sequence_data: *mut c_void,
    pub frame_data: *mut c_void,
}

/// Interaction callback stubs.
#[repr(C)]
pub struct PF_InteractCallbacks {
    pub num_callbacks: i32,
    // Simplified — real AE has many more callback pointers here
    pub reserved: [*mut c_void; 16],
}

/// Parameter definition.
#[repr(C)]
pub struct PF_ParamDef {
    pub id: i32,
    pub param_type: c_int,
    pub name: [c_char; 32],
    pub flags: u32,
    // Union of all param types — simplified to raw bytes
    pub u: PF_ParamUnion,
}

/// Simplified parameter value union.
#[repr(C)]
pub union PF_ParamUnion {
    pub slider: PF_SliderDef,
    pub float_slider: PF_FloatSliderDef,
    pub checkbox: PF_CheckboxDef,
    pub color: PF_ColorDef,
    pub angle: PF_AngleDef,
    pub raw: [u8; 64],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PF_SliderDef {
    pub value: i32,
    pub valid_min: i32,
    pub valid_max: i32,
    pub slider_min: i32,
    pub slider_max: i32,
    pub dflt: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PF_FloatSliderDef {
    pub value: f64,
    pub valid_min: f64,
    pub valid_max: f64,
    pub slider_min: f64,
    pub slider_max: f64,
    pub dflt: f64,
    pub precision: i16,
    pub display_flags: i16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PF_CheckboxDef {
    pub value: i32,
    pub dflt: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PF_ColorDef {
    pub value: PF_Pixel8,
    pub dflt: PF_Pixel8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PF_AngleDef {
    pub value: i32, // Fixed point: degrees * 65536
    pub dflt: i32,
}

// ---- Entry point function type ----

/// The main entry point exported by AE effect plugins.
pub type AeEntryFn = unsafe extern "C" fn(
    cmd: c_int,
    in_data: *mut PF_InData,
    out_data: *mut PF_OutData,
    params: *mut *mut PF_ParamDef,
    output: *mut PF_EffectWorld,
    extra: *mut c_void,
) -> c_int;
