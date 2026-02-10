use crate::abi::PF_EffectWorld;

/// Suite for creating and managing PF_EffectWorld pixel buffers.
pub struct WorldSuite;

impl WorldSuite {
    /// Allocate a new effect world (pixel buffer) in 8-bit ARGB.
    pub fn new_world_8bit(width: i32, height: i32) -> PF_EffectWorld {
        let rowbytes = width * 4; // 4 bytes per pixel (ARGB)
        let size = (rowbytes * height) as usize;
        let mut data = vec![0u8; size];
        let ptr = data.as_mut_ptr();
        std::mem::forget(data); // Transfer ownership to C world

        PF_EffectWorld {
            world_flags: 0,
            width,
            height,
            rowbytes,
            data: ptr,
        }
    }

    /// Free a world allocated by `new_world_8bit`.
    ///
    /// # Safety
    /// The world must have been created by `new_world_8bit` and not already freed.
    pub unsafe fn dispose_world(world: &mut PF_EffectWorld) {
        if !world.data.is_null() {
            let size = (world.rowbytes * world.height) as usize;
            drop(Vec::from_raw_parts(world.data, size, size));
            world.data = std::ptr::null_mut();
        }
    }

    /// Copy RGBA8 data into an AE-format effect world (ARGB byte order).
    pub fn copy_rgba_to_world(rgba: &[u8], world: &mut PF_EffectWorld) {
        let pixel_count = (world.width * world.height) as usize;
        if rgba.len() < pixel_count * 4 {
            return;
        }

        unsafe {
            let dst = std::slice::from_raw_parts_mut(world.data, pixel_count * 4);
            for i in 0..pixel_count {
                let si = i * 4;
                let di = i * 4;
                // RGBA → ARGB
                dst[di] = rgba[si + 3]; // A
                dst[di + 1] = rgba[si]; // R
                dst[di + 2] = rgba[si + 1]; // G
                dst[di + 3] = rgba[si + 2]; // B
            }
        }
    }

    /// Copy an AE-format effect world (ARGB) to RGBA8 data.
    pub fn copy_world_to_rgba(world: &PF_EffectWorld, rgba: &mut [u8]) {
        let pixel_count = (world.width * world.height) as usize;
        if rgba.len() < pixel_count * 4 {
            return;
        }

        unsafe {
            let src = std::slice::from_raw_parts(world.data, pixel_count * 4);
            for i in 0..pixel_count {
                let si = i * 4;
                let di = i * 4;
                // ARGB → RGBA
                rgba[di] = src[si + 1]; // R
                rgba[di + 1] = src[si + 2]; // G
                rgba[di + 2] = src[si + 3]; // B
                rgba[di + 3] = src[si]; // A
            }
        }
    }
}
