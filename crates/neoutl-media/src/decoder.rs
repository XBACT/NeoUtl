use std::path::{Path, PathBuf};
use std::time::Duration;

use tracing::info;

use crate::error::MediaError;
use crate::format::MediaInfo;

// Re-export image for format detection
pub use image;

/// Decoded video frame in RGBA8 format.
pub struct DecodedFrame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    pub timestamp: Duration,
    pub frame_number: i64,
}

/// Video decoder that wraps FFmpeg (via ffmpeg-next) or a stub.
///
/// The decoder opens a video file, seeks to positions, and decodes
/// individual frames into RGBA8 pixel buffers.
pub struct VideoDecoder {
    path: PathBuf,
    info: MediaInfo,
    current_frame: i64,
}

impl VideoDecoder {
    /// Open a video file for decoding.
    pub fn open(path: &Path) -> Result<Self, MediaError> {
        let info = crate::format::probe(path)?;
        info!(path = %path.display(), "Opened video decoder");

        Ok(Self {
            path: path.to_owned(),
            info,
            current_frame: 0,
        })
    }

    /// Get media info for the opened file.
    pub fn info(&self) -> &MediaInfo {
        &self.info
    }

    /// Get the file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Total number of frames (estimated).
    pub fn total_frames(&self) -> i64 {
        self.info
            .video
            .as_ref()
            .map(|v| v.total_frames)
            .unwrap_or(0)
    }

    /// Frames per second.
    pub fn fps(&self) -> f64 {
        self.info.video.as_ref().map(|v| v.fps).unwrap_or(30.0)
    }

    /// Video width.
    pub fn width(&self) -> u32 {
        self.info.video.as_ref().map(|v| v.width).unwrap_or(1920)
    }

    /// Video height.
    pub fn height(&self) -> u32 {
        self.info.video.as_ref().map(|v| v.height).unwrap_or(1080)
    }

    /// Seek to a specific frame number.
    pub fn seek_to_frame(&mut self, frame: i64) -> Result<(), MediaError> {
        if frame < 0 {
            return Err(MediaError::SeekFailed(frame));
        }
        self.current_frame = frame;
        // TODO: Actual FFmpeg seek implementation
        Ok(())
    }

    /// Decode the next frame.
    ///
    /// Returns `None` when end of stream is reached.
    pub fn decode_next(&mut self) -> Result<Option<DecodedFrame>, MediaError> {
        let total = self.total_frames();
        if total > 0 && self.current_frame >= total {
            return Ok(None);
        }

        let w = self.width();
        let h = self.height();
        let fps = self.fps();

        // TODO: Real FFmpeg decode. For now generate a test pattern.
        let frame_number = self.current_frame;
        let timestamp = Duration::from_secs_f64(frame_number as f64 / fps);

        let mut data = vec![0u8; (w * h * 4) as usize];
        generate_test_pattern(&mut data, w, h, frame_number);

        self.current_frame += 1;

        Ok(Some(DecodedFrame {
            width: w,
            height: h,
            data,
            timestamp,
            frame_number,
        }))
    }

    /// Decode a specific frame by number.
    pub fn decode_frame(&mut self, frame: i64) -> Result<DecodedFrame, MediaError> {
        self.seek_to_frame(frame)?;
        self.decode_next()?
            .ok_or(MediaError::DecodeFailed {
                frame,
                message: "End of stream".into(),
            })
    }
}

/// Loads a still image (PNG/JPG/BMP/WebP/GIF/TIFF) and returns RGBA8 data.
pub struct ImageDecoder;

impl ImageDecoder {
    /// Load an image file and return a DecodedFrame with RGBA8 data.
    pub fn load(path: &Path) -> Result<DecodedFrame, MediaError> {
        let img = image::open(path).map_err(|e| MediaError::OpenFailed(format!(
            "Failed to open image {}: {e}", path.display()
        )))?;
        let rgba = img.to_rgba8();
        let (w, h) = (rgba.width(), rgba.height());
        Ok(DecodedFrame {
            width: w,
            height: h,
            data: rgba.into_raw(),
            timestamp: Duration::ZERO,
            frame_number: 0,
        })
    }
}

/// Generate a simple color-cycling test pattern for development.
fn generate_test_pattern(data: &mut [u8], width: u32, height: u32, frame: i64) {
    let phase = (frame as f64 * 0.02).sin() * 0.5 + 0.5;
    for y in 0..height {
        for x in 0..width {
            let idx = ((y * width + x) * 4) as usize;
            let fx = x as f64 / width as f64;
            let fy = y as f64 / height as f64;
            data[idx] = ((fx * 255.0) as u8).wrapping_add((phase * 30.0) as u8); // R
            data[idx + 1] = ((fy * 255.0) as u8).wrapping_add((phase * 60.0) as u8); // G
            data[idx + 2] = (((1.0 - fx) * 255.0) as u8).wrapping_add((phase * 90.0) as u8); // B
            data[idx + 3] = 255; // A
        }
    }
}
