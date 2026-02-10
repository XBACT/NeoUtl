use std::path::Path;
use std::time::Duration;

/// Information about a media file.
#[derive(Debug, Clone)]
pub struct MediaInfo {
    pub path: String,
    pub duration: Duration,
    pub video: Option<VideoStreamInfo>,
    pub audio: Option<AudioStreamInfo>,
    pub container_format: String,
}

#[derive(Debug, Clone)]
pub struct VideoStreamInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: String,
    pub pixel_format: String,
    pub total_frames: i64,
    pub bitrate: i64,
}

#[derive(Debug, Clone)]
pub struct AudioStreamInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub codec: String,
    pub bitrate: i64,
}

/// Image file extensions we can decode with the `image` crate.
const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "bmp", "gif", "webp", "tiff", "tif", "ico", "pnm", "pbm", "pgm", "ppm",
];

fn is_image_extension(ext: &str) -> bool {
    IMAGE_EXTENSIONS.contains(&ext)
}

/// Probe a media file and return its metadata.
///
/// For image files, uses `image::image_dimensions()` for real width/height.
/// Video/audio files still return stub metadata (until FFmpeg is added).
pub fn probe(path: &Path) -> Result<MediaInfo, super::MediaError> {
    if !path.exists() {
        return Err(super::MediaError::OpenFailed(format!(
            "File not found: {}",
            path.display()
        )));
    }

    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("unknown")
        .to_lowercase();

    // For image files, use the image crate to get real dimensions
    if is_image_extension(&extension) {
        match image::image_dimensions(path) {
            Ok((width, height)) => {
                return Ok(MediaInfo {
                    path: path.to_string_lossy().into_owned(),
                    duration: Duration::ZERO,
                    video: Some(VideoStreamInfo {
                        width,
                        height,
                        fps: 0.0,
                        codec: extension.clone(),
                        pixel_format: "rgba8".to_string(),
                        total_frames: 1,
                        bitrate: 0,
                    }),
                    audio: None,
                    container_format: extension,
                });
            }
            Err(e) => {
                tracing::warn!(
                    path = %path.display(),
                    error = %e,
                    "Failed to read image dimensions, falling back to stub"
                );
            }
        }
    }

    // For video/audio or failed image probing, return stub
    tracing::warn!(
        path = %path.display(),
        "Media probing not yet implemented for video, returning stub info"
    );

    Ok(MediaInfo {
        path: path.to_string_lossy().into_owned(),
        duration: Duration::ZERO,
        video: Some(VideoStreamInfo {
            width: 1920,
            height: 1080,
            fps: 30.0,
            codec: format!("stub-{extension}"),
            pixel_format: "yuv420p".to_string(),
            total_frames: 0,
            bitrate: 0,
        }),
        audio: None,
        container_format: extension,
    })
}
