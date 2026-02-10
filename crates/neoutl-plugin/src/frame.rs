use bytemuck::{Pod, Zeroable};

/// Pixel format enumeration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum PixelFormat {
    Rgba8,
    Bgra8,
    RgbaF32,
    Yuv420p,
    Nv12,
}

impl PixelFormat {
    /// Bytes per pixel for packed formats.
    pub fn bytes_per_pixel(&self) -> usize {
        match self {
            Self::Rgba8 | Self::Bgra8 => 4,
            Self::RgbaF32 => 16,
            Self::Yuv420p | Self::Nv12 => 0, // planar — use plane-specific sizes
        }
    }
}

/// A single RGBA8 pixel.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Pixel8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// A single RGBA float pixel.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct PixelF32 {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// CPU-side frame buffer holding raw pixel data.
#[derive(Debug, Clone)]
pub struct CpuFrame {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub data: Vec<u8>,
    pub stride: u32,
}

impl CpuFrame {
    /// Create a new RGBA8 frame filled with zeros.
    pub fn new_rgba8(width: u32, height: u32) -> Self {
        let stride = width * 4;
        let data = vec![0u8; (stride * height) as usize];
        Self {
            width,
            height,
            format: PixelFormat::Rgba8,
            data,
            stride,
        }
    }

    /// Create a new RGBA float frame filled with zeros.
    pub fn new_rgba_f32(width: u32, height: u32) -> Self {
        let stride = width * 16;
        let data = vec![0u8; (stride * height) as usize];
        Self {
            width,
            height,
            format: PixelFormat::RgbaF32,
            data,
            stride,
        }
    }

    /// Total byte size of pixel data.
    pub fn byte_size(&self) -> usize {
        self.data.len()
    }

    /// Get a row of pixels as a byte slice.
    pub fn row(&self, y: u32) -> &[u8] {
        let start = (y * self.stride) as usize;
        let end = start + self.stride as usize;
        &self.data[start..end]
    }

    /// Get a mutable row of pixels.
    pub fn row_mut(&mut self, y: u32) -> &mut [u8] {
        let start = (y * self.stride) as usize;
        let end = start + self.stride as usize;
        &mut self.data[start..end]
    }
}

/// Unified frame buffer — can be either CPU or GPU backed.
pub enum FrameBuffer {
    Cpu(CpuFrame),
    Gpu(wgpu::Texture),
}

impl FrameBuffer {
    /// Ensure we have a CPU frame, downloading from GPU if necessary.
    /// For GPU textures this is a stub — actual download requires device/queue.
    pub fn as_cpu_frame(&self) -> Result<&CpuFrame, super::PluginError> {
        match self {
            Self::Cpu(frame) => Ok(frame),
            Self::Gpu(_) => Err(super::PluginError::RenderFailed(
                "GPU frame must be downloaded to CPU first".into(),
            )),
        }
    }

    pub fn into_cpu_frame(self) -> Result<CpuFrame, super::PluginError> {
        match self {
            Self::Cpu(frame) => Ok(frame),
            Self::Gpu(_) => Err(super::PluginError::RenderFailed(
                "GPU frame must be downloaded to CPU first".into(),
            )),
        }
    }

    pub fn width(&self) -> u32 {
        match self {
            Self::Cpu(f) => f.width,
            Self::Gpu(t) => t.width(),
        }
    }

    pub fn height(&self) -> u32 {
        match self {
            Self::Cpu(f) => f.height,
            Self::Gpu(t) => t.height(),
        }
    }
}
