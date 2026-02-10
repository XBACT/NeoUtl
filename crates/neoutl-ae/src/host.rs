use std::ptr;

use crate::abi::*;
use crate::suites::WorldSuite;

/// The After Effects host environment.
///
/// Sets up the PF_InData and related structures that AE plugins expect.
pub struct AeHost {
    width: i32,
    height: i32,
    fps: f64,
}

impl AeHost {
    pub fn new(width: i32, height: i32, fps: f64) -> Self {
        Self { width, height, fps }
    }

    /// Create a PF_InData for calling a plugin.
    ///
    /// The caller must ensure the returned struct (and its pointers) live
    /// long enough for the plugin call.
    pub fn create_in_data(&self, time: i32) -> PF_InData {
        PF_InData {
            inter: PF_InteractCallbacks {
                num_callbacks: 0,
                reserved: [ptr::null_mut(); 16],
            },
            utils: ptr::null_mut(),
            effect_ref: ptr::null_mut(),
            quality: PF_QUALITY_HI,
            version_major: 1,
            version_minor: 0,
            version_patch: 0,
            current_time: time,
            time_step: 1,
            time_scale: self.fps as i32,
            local_time_step: 1,
            width: self.width,
            height: self.height,
            extent_hint: PF_Rect {
                left: 0,
                top: 0,
                right: self.width,
                bottom: self.height,
            },
            output_origin_x: 0,
            output_origin_y: 0,
            downsample_x_num: 1,
            downsample_x_den: 1,
            downsample_y_num: 1,
            downsample_y_den: 1,
            pixel_aspect_ratio: PF_RationalScale { num: 1, den: 1 },
            src: ptr::null_mut(),
            global_data: ptr::null_mut(),
            sequence_data: ptr::null_mut(),
            frame_data: ptr::null_mut(),
        }
    }

    /// Create a PF_OutData for receiving plugin results.
    pub fn create_out_data(&self) -> PF_OutData {
        PF_OutData {
            return_msg: [0; 256],
            width: self.width,
            height: self.height,
            origin_x: 0,
            origin_y: 0,
            out_flags: 0,
            out_flags2: 0,
            global_data: ptr::null_mut(),
            sequence_data: ptr::null_mut(),
            frame_data: ptr::null_mut(),
        }
    }

    /// Create a source effect world from RGBA data.
    pub fn create_source_world(&self, rgba_data: &[u8]) -> PF_EffectWorld {
        let mut world = WorldSuite::new_world_8bit(self.width, self.height);
        WorldSuite::copy_rgba_to_world(rgba_data, &mut world);
        world
    }

    /// Create an empty output effect world.
    pub fn create_output_world(&self) -> PF_EffectWorld {
        WorldSuite::new_world_8bit(self.width, self.height)
    }
}
