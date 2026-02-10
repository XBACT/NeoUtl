use std::path::{Path, PathBuf};

use tracing::info;

use crate::error::MediaError;

/// Output codec configuration.
#[derive(Debug, Clone)]
pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: String,
    pub bitrate: i64,
    pub pixel_format: String,
}

impl Default for EncoderConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 30.0,
            codec: "h264".to_string(),
            bitrate: 8_000_000,
            pixel_format: "yuv420p".to_string(),
        }
    }
}

/// Video encoder that wraps FFmpeg (via ffmpeg-next) or a stub.
pub struct VideoEncoder {
    path: PathBuf,
    config: EncoderConfig,
    frames_written: i64,
    finalized: bool,
}

impl VideoEncoder {
    /// Create a new encoder writing to the specified output path.
    pub fn create(path: &Path, config: EncoderConfig) -> Result<Self, MediaError> {
        info!(
            path = %path.display(),
            codec = %config.codec,
            resolution = format!("{}x{}", config.width, config.height),
            "Created video encoder"
        );

        // TODO: Real FFmpeg encoder initialization
        Ok(Self {
            path: path.to_owned(),
            config,
            frames_written: 0,
            finalized: false,
        })
    }

    /// Write a single RGBA8 frame.
    pub fn write_frame(&mut self, rgba_data: &[u8]) -> Result<(), MediaError> {
        let expected_size = (self.config.width * self.config.height * 4) as usize;
        if rgba_data.len() != expected_size {
            return Err(MediaError::EncodeFailed(format!(
                "Frame size mismatch: expected {expected_size}, got {}",
                rgba_data.len()
            )));
        }

        // TODO: Real FFmpeg encode: RGBA→YUV conversion + encode + mux
        self.frames_written += 1;
        Ok(())
    }

    /// Number of frames written so far.
    pub fn frames_written(&self) -> i64 {
        self.frames_written
    }

    /// Output path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Configuration.
    pub fn config(&self) -> &EncoderConfig {
        &self.config
    }

    /// Finalize the output file (flush buffers, write trailer).
    pub fn finalize(&mut self) -> Result<(), MediaError> {
        if self.finalized {
            return Ok(());
        }

        info!(
            path = %self.path.display(),
            frames = self.frames_written,
            "Finalizing video output"
        );

        // TODO: Real FFmpeg finalization
        self.finalized = true;
        Ok(())
    }
}

impl Drop for VideoEncoder {
    fn drop(&mut self) {
        if !self.finalized {
            let _ = self.finalize();
        }
    }
}
